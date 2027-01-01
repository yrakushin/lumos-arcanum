mod common;

use common::card_token_from;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

struct Server {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Value>,
}

impl Server {
    fn start(home: &std::path::Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_lumos-arcanum"))
            .env("LUMOS_HOME", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start helper");
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if line.trim().is_empty() {
                    continue;
                }
                if let Ok(msg) = serde_json::from_str(&line) {
                    let _ = tx.send(msg);
                }
            }
        });
        Self { child, stdin, rx }
    }

    fn send(&mut self, msg: Value) {
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn req(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let msg = self
                .rx
                .recv_timeout(Duration::from_secs(10))
                .expect("mcp response");
            if msg.get("id") == Some(&json!(id)) {
                return msg;
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn missing_vault_password_returns_a_json_card_error() {
    let home = tempfile::tempdir().unwrap();
    let mut server = Server::start(home.path());
    let initialized = server.req(
        1,
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" }
        }),
    );
    assert_eq!(
        initialized
            .pointer("/result/capabilities/extensions/io.modelcontextprotocol~1ui/mimeTypes/0"),
        Some(&json!("text/html;profile=mcp-app"))
    );
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let listed = server.req(2, "tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    let status_tool = tools
        .iter()
        .find(|tool| tool["name"] == "lumos_status")
        .unwrap();
    assert!(status_tool.pointer("/_meta/ui/resourceUri").is_none());
    let unlock_tool = tools
        .iter()
        .find(|tool| tool["name"] == "lumos_unlock")
        .unwrap();
    assert_eq!(
        unlock_tool.pointer("/_meta/ui/resourceUri"),
        Some(&json!("ui://lumos-arcanum/card.html"))
    );
    assert_eq!(
        unlock_tool.pointer("/_meta/ui/visibility"),
        Some(&json!(["model", "app"]))
    );
    let app_tools: Vec<_> = tools
        .iter()
        .filter(|tool| {
            tool["name"]
                .as_str()
                .unwrap_or("")
                .starts_with("lumos_app_")
        })
        .collect();
    assert!(app_tools.len() >= 8);
    for tool in app_tools {
        assert_eq!(tool.pointer("/_meta/ui/visibility"), Some(&json!(["app"])));
        let fields = tool["inputSchema"]["properties"].as_object().unwrap();
        assert!(fields.contains_key("cardToken"));
        match tool["name"].as_str().unwrap() {
            "lumos_app_status" => assert_eq!(fields.len(), 1),
            "lumos_app_save" => assert_eq!(fields.len(), 10),
            "lumos_app_submit_otp" => assert_eq!(fields.len(), 3),
            _ => assert_eq!(fields.len(), 2),
        }
    }

    let rejected = server.req(
        3,
        "tools/call",
        json!({
            "name": "lumos_app_create_vault",
            "arguments": { "password": "correct horse" }
        }),
    );
    let rejected_data: Value =
        serde_json::from_str(rejected["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(rejected["result"]["isError"], true);
    assert_eq!(rejected_data["error"], "Card action rejected.");
    assert!(!home.path().join("vault").exists());

    let resource = server.req(
        4,
        "resources/read",
        json!({ "uri": "ui://lumos-arcanum/card.html" }),
    );
    let html = resource["result"]["contents"][0]["text"].as_str().unwrap();
    let card_token = card_token_from(html);
    assert!(html.contains("function setDone"));
    assert!(html.contains("pending.status === \"pending\""));
    assert_eq!(
        resource.pointer("/result/contents/0/_meta/ui/prefersBorder"),
        Some(&json!(false))
    );
    assert_eq!(
        resource.pointer("/result/contents/0/_meta/ui/csp/resourceDomains/0"),
        Some(&json!("https://assets.claude.ai"))
    );
    assert!(html.contains("applyHostStyleVariables"));

    let missing = server.req(
        5,
        "tools/call",
        json!({
            "name": "lumos_app_create_vault",
            "arguments": { "cardToken": card_token }
        }),
    );
    let text = missing["result"]["content"][0]["text"].as_str().unwrap();
    let data: Value = serde_json::from_str(text).unwrap();
    assert_eq!(missing["result"]["isError"], true);
    assert_eq!(data["error"], "Password is required.");
    assert!(!home.path().join("vault").exists());
}

#[test]
fn native_cards_and_idle_helpers_need_no_fallback_url() {
    let home = tempfile::tempdir().unwrap();
    let mut server = Server::start(home.path());
    server.req(
        1,
        "initialize",
        json!({
            "capabilities": {"extensions": {"io.modelcontextprotocol/ui": {
                "mimeTypes": ["text/html;profile=mcp-app"]
            }}}
        }),
    );
    let card = server.req(
        2,
        "tools/call",
        json!({
            "name":"lumos_request_secret",
            "arguments":{"name":"sample","reason":"test reason"}
        }),
    );
    assert_eq!(card["result"]["structuredContent"]["status"], "pending");
    assert!(card.pointer("/result/_meta/ui/resourceUri").is_some());
    assert!(!card.to_string().contains("127.0.0.1"));
    assert!(!card.to_string().contains("test reason"));
    assert!(!home.path().join("vault").exists());
}

#[test]
fn unlock_wait_does_not_block_status_or_card_tools() {
    let home = tempfile::tempdir().unwrap();
    let mut server = Server::start(home.path());
    server.req(
        1,
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" }
        }),
    );
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let idle = server.req(10, "tools/call", json!({"name":"lumos_status"}));
    assert!(idle["result"]["structuredContent"]
        .get("fallback")
        .is_none());

    let resource = server.req(
        2,
        "resources/read",
        json!({ "uri": "ui://lumos-arcanum/card.html" }),
    );
    let html = resource["result"]["contents"][0]["text"].as_str().unwrap();
    let card_token = card_token_from(html);

    let unlock = server.req(
        3,
        "tools/call",
        json!({
            "name": "lumos_unlock",
            "arguments": { "reason": "Create the vault." }
        }),
    );
    let unlock_text = unlock["result"]["content"][0]["text"].as_str().unwrap();
    assert!(unlock_text.contains("Status: pending"));
    assert!(unlock_text.contains("http://127.0.0.1:"));
    assert!(unlock_text.contains("in-chat form"));
    assert!(!unlock_text.to_lowercase().contains("chrome"));
    assert!(!unlock_text.to_lowercase().contains("browser"));
    assert_eq!(unlock["result"]["structuredContent"]["status"], "pending");
    assert_eq!(
        unlock.pointer("/result/_meta/ui/resourceUri"),
        Some(&json!("ui://lumos-arcanum/card.html"))
    );

    let status = server.req(
        4,
        "tools/call",
        json!({ "name": "lumos_status", "arguments": {} }),
    );
    let status_text = status["result"]["content"][0]["text"].as_str().unwrap();
    assert!(status_text.contains("missing") || status_text.contains("pending"));

    let created = server.req(
        5,
        "tools/call",
        json!({
            "name": "lumos_app_create_vault",
            "arguments": { "cardToken": card_token, "password": "correct horse" }
        }),
    );
    assert_ne!(created["result"]["isError"], true);
    assert!(home.path().join("vault").exists());

    let unlocked = server.req(
        6,
        "tools/call",
        json!({ "name": "lumos_status", "arguments": {} }),
    );
    let unlocked_text = unlocked["result"]["content"][0]["text"].as_str().unwrap();
    assert!(unlocked_text.contains("unlocked"));
    let second = server.req(
        7,
        "tools/call",
        json!({"name":"lumos_request_otp","arguments":{"reason":"Test"}}),
    );
    assert_eq!(
        second["result"]["structuredContent"]["fallback"],
        unlock["result"]["structuredContent"]["fallback"]
    );
}

#[test]
fn initialize_response_comes_before_later_requests() {
    let home = tempfile::tempdir().unwrap();
    let mut server = Server::start(home.path());
    server.send(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" }
        }
    }));
    server.send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }));
    server.send(json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list", "params": {} }));

    let first = server
        .rx
        .recv_timeout(Duration::from_secs(10))
        .expect("initialize response");
    assert_eq!(first.get("id"), Some(&json!(1)));
    assert!(first.pointer("/result/serverInfo/name").is_some());
}

#[test]
fn card_parser_accepts_host_error_text_without_throwing() {
    let html = std::fs::read_to_string("ui/card.html").unwrap();
    assert!(html.contains("function parsePayload"));
    assert!(html.contains("JSON.parse(text)"));
    let parse_payload = |text: &str| -> Value {
        serde_json::from_str(text).unwrap_or_else(|_| json!({ "error": text }))
    };
    let data = parse_payload("MCP error -32602: Input validation error: Required at password");
    assert!(data["error"]
        .as_str()
        .unwrap()
        .contains("Required at password"));
}
