mod common;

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

    fn recv(&self) -> Value {
        self.rx
            .recv_timeout(Duration::from_secs(10))
            .expect("mcp message")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn unlock_form_stays_in_chat_and_hides_the_password_from_the_model() {
    let home = tempfile::tempdir().unwrap();
    let mut server = Server::start(home.path());
    server.send(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": { "elicitation": { "form": {} } },
            "clientInfo": { "name": "test", "version": "0" }
        }
    }));
    let initialized = server.recv();
    assert_eq!(initialized.get("id"), Some(&json!(1)));
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    server.send(json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/list" }));
    let catalog = server.recv();
    let tools = catalog["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 10);
    assert!(tools.iter().all(|tool| tool.get("_meta").is_none()));
    assert!(!catalog.to_string().contains("lumos_app_"));

    server.send(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "lumos_unlock",
            "arguments": { "reason": "Create the vault." }
        }
    }));

    let elicit = loop {
        let msg = server.recv();
        if msg.get("method").and_then(Value::as_str) == Some("elicitation/create") {
            break msg;
        }
    };
    assert_eq!(elicit["params"]["mode"], "form");
    assert!(elicit["params"]["requestedSchema"]["properties"]["password"].is_object());
    let elicit_id = elicit.get("id").cloned().unwrap();
    server.send(json!({
        "jsonrpc": "2.0",
        "id": elicit_id,
        "result": {
            "action": "accept",
            "content": {
                "password": "correct horse",
                "confirm": "correct horse"
            }
        }
    }));

    let unlock = loop {
        let msg = server.recv();
        if msg.get("id") == Some(&json!(2)) {
            break msg;
        }
    };
    let text = unlock["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("unlocked"));
    assert!(!text.contains("correct horse"));
    assert!(home.path().join("vault").exists());

    server.send(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "lumos_request_secret",
            "arguments": { "name": "api-key", "reason": "Save a test secret." }
        }
    }));
    let save_form = loop {
        let msg = server.recv();
        if msg.get("method").and_then(Value::as_str) == Some("elicitation/create") {
            break msg;
        }
    };
    let save_id = save_form.get("id").cloned().unwrap();
    server.send(json!({
        "jsonrpc": "2.0",
        "id": save_id,
        "result": {
            "action": "accept",
            "content": { "name": "ключ", "value": "dummy-test-value" }
        }
    }));
    let saved = loop {
        let msg = server.recv();
        if msg.get("id") == Some(&json!(3)) {
            break msg;
        }
    };
    let saved_text = saved["result"]["content"][0]["text"].as_str().unwrap();
    assert!(saved_text.contains("saved"));
    assert!(saved_text.contains("ключ"));
    assert!(!saved_text.contains("dummy-test-value"));

    server.send(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": { "name": "lumos_status", "arguments": {} }
    }));
    let status = loop {
        let msg = server.recv();
        if msg.get("id") == Some(&json!(4)) {
            break msg;
        }
    };
    let status_text = status["result"]["content"][0]["text"].as_str().unwrap();
    assert!(status_text.contains("unlocked"));
    assert!(!status_text.contains("127.0.0.1"));
    assert!(!status_text.contains("fallback"));
    assert!(!status_text.contains("Save a test secret."));
    assert_eq!(
        status["result"]["structuredContent"]["pending"]["status"],
        "saved"
    );

    for (args, expected) in [
        (json!({}), json!({"secret":["ключ"],"login":[]})),
        (json!({"name":"absent"}), json!({"secret":[],"login":[]})),
    ] {
        server.send(json!({
            "jsonrpc": "2.0", "id": 11, "method": "tools/call",
            "params": {"name": "lumos_list", "arguments": args}
        }));
        let result = &server.recv()["result"];
        assert_eq!(result["structuredContent"], expected);
        assert_eq!(result["content"][0]["text"], expected.to_string());
    }
    server.send(json!({
        "jsonrpc": "2.0", "id": 12, "method": "tools/call",
        "params": {"name": "lumos_list", "arguments": {"name":"ключ","detailed":true}}
    }));
    let detailed = server.recv();
    let items = &detailed["result"]["structuredContent"]["items"];
    assert_eq!(items[0]["name"], "ключ");
    assert!(items[0]["updatedAt"].is_string());
    assert_eq!(detailed["result"]["content"][0]["text"], items.to_string());
    assert!(!detailed.to_string().contains("dummy-test-value"));

    server.send(json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "lumos_replace",
            "arguments": { "name": "ключ", "reason": "Replace the test secret." }
        }
    }));
    let replace_form = loop {
        let msg = server.recv();
        if msg.get("method").and_then(Value::as_str) == Some("elicitation/create") {
            break msg;
        }
    };
    assert!(replace_form["params"]["requestedSchema"]["properties"]["value"].is_object());
    assert!(replace_form["params"]["requestedSchema"]["properties"]["name"].is_null());
    let replace_id = replace_form.get("id").cloned().unwrap();
    server.send(json!({
        "jsonrpc": "2.0",
        "id": replace_id,
        "result": {
            "action": "accept",
            "content": { "value": "dummy-replaced-value" }
        }
    }));
    let replaced = loop {
        let msg = server.recv();
        if msg.get("id") == Some(&json!(5)) {
            break msg;
        }
    };
    let replaced_text = replaced["result"]["content"][0]["text"].as_str().unwrap();
    assert!(replaced_text.contains("saved"));
    assert!(!replaced_text.contains("dummy-replaced-value"));

    server.send(json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": {
            "name": "lumos_reveal",
            "arguments": { "name": "ключ", "reason": "Reveal the test secret." }
        }
    }));
    let reveal_confirm = loop {
        let msg = server.recv();
        if msg.get("method").and_then(Value::as_str) == Some("elicitation/create") {
            break msg;
        }
    };
    let reveal_confirm_id = reveal_confirm.get("id").cloned().unwrap();
    server.send(json!({
        "jsonrpc": "2.0",
        "id": reveal_confirm_id,
        "result": { "action": "accept", "content": { "reveal": true } }
    }));
    let reveal_form = loop {
        let msg = server.recv();
        if msg.get("method").and_then(Value::as_str) == Some("elicitation/create") {
            break msg;
        }
    };
    let reveal_message = reveal_form["params"]["message"].as_str().unwrap();
    assert!(reveal_message.contains("dummy-replaced-value"));
    let reveal_form_id = reveal_form.get("id").cloned().unwrap();
    server.send(json!({
        "jsonrpc": "2.0",
        "id": reveal_form_id,
        "result": { "action": "accept", "content": { "done": true } }
    }));
    let revealed = loop {
        let msg = server.recv();
        if msg.get("id") == Some(&json!(6)) {
            break msg;
        }
    };
    let revealed_text = revealed["result"]["content"][0]["text"].as_str().unwrap();
    assert!(revealed_text.contains("shown"));
    assert!(!revealed_text.contains("dummy-replaced-value"));

    server.send(json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "lumos_request_otp",
            "arguments": { "reason": "Enter a test code.", "name": "otp" }
        }
    }));
    let otp_form = loop {
        let msg = server.recv();
        if msg.get("method").and_then(Value::as_str) == Some("elicitation/create") {
            break msg;
        }
    };
    let otp_id = otp_form.get("id").cloned().unwrap();
    server.send(json!({
        "jsonrpc": "2.0",
        "id": otp_id,
        "result": { "action": "accept", "content": { "code": "654321" } }
    }));
    let otp = loop {
        let msg = server.recv();
        if msg.get("id") == Some(&json!(7)) {
            break msg;
        }
    };
    let otp_text = otp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(otp_text.contains("otp"));
    assert!(!otp_text.contains("654321"));

    server.send(json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": {
            "name": "lumos_delete",
            "arguments": { "name": "ключ", "reason": "Delete the test secret." }
        }
    }));
    let delete_form = loop {
        let msg = server.recv();
        if msg.get("method").and_then(Value::as_str) == Some("elicitation/create") {
            break msg;
        }
    };
    let delete_id = delete_form.get("id").cloned().unwrap();
    server.send(json!({
        "jsonrpc": "2.0",
        "id": delete_id,
        "result": { "action": "accept", "content": { "delete": true } }
    }));
    let deleted = loop {
        let msg = server.recv();
        if msg.get("id") == Some(&json!(8)) {
            break msg;
        }
    };
    let deleted_text = deleted["result"]["content"][0]["text"].as_str().unwrap();
    assert!(deleted_text.contains("deleted"));

    server.send(json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": { "name": "lumos_list", "arguments": {} }
    }));
    let listed = loop {
        let msg = server.recv();
        if msg.get("id") == Some(&json!(9)) {
            break msg;
        }
    };
    let listed_text = listed["result"]["content"][0]["text"].as_str().unwrap();
    assert!(!listed_text.contains("ключ"));
    assert!(!listed_text.contains("dummy-replaced-value"));
}
