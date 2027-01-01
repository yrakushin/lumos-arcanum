use crate::app::{handle_app, require_card_token};
use crate::card::load_card_html;
use crate::envfile::write_env_value;
use crate::fallback::{start_fallback, Fallback};
use crate::login::fill_login;
use crate::names::{assert_name, login_name, normalize_site};
use crate::session::Session;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{oneshot, Mutex, OnceCell};

const CARD_URI: &str = "ui://lumos-arcanum/card.html";
const MIME: &str = "text/html;profile=mcp-app";
const ELICIT_TIMEOUT: Duration = Duration::from_secs(10 * 60);

pub struct Helper {
    pub session: Session,
    pub card_token: String,
}

struct Runtime {
    helper: Helper,
    stdout: Mutex<tokio::io::Stdout>,
    pending: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    next_id: AtomicU64,
    form_elicitation: AtomicBool,
    native_card: AtomicBool,
    fallback: OnceCell<Fallback>,
    elicit_lock: Mutex<()>,
}

pub async fn serve_stdio(helper: Helper) -> std::io::Result<()> {
    let runtime = Arc::new(Runtime {
        helper,
        stdout: Mutex::new(tokio::io::stdout()),
        pending: Mutex::new(HashMap::new()),
        next_id: AtomicU64::new(1),
        form_elicitation: AtomicBool::new(false),
        native_card: AtomicBool::new(false),
        fallback: OnceCell::new(),
        elicit_lock: Mutex::new(()),
    });
    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();
    let mut initialized = false;
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(_) => continue,
        };
        if is_client_response(&message) {
            deliver_response(&runtime, message).await;
            continue;
        }
        if message.get("id").is_none() {
            continue;
        }
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        if !initialized {
            let response = handle_rpc(&runtime, &message).await;
            write_stdout(&runtime, &response).await;
            if method == "initialize" {
                initialized = true;
            }
            continue;
        }
        let runtime = runtime.clone();
        tokio::spawn(async move {
            let response = handle_rpc(&runtime, &message).await;
            write_stdout(&runtime, &response).await;
        });
    }
    Ok(())
}

fn is_client_response(message: &Value) -> bool {
    message.get("id").is_some()
        && message.get("method").is_none()
        && (message.get("result").is_some() || message.get("error").is_some())
}

async fn deliver_response(runtime: &Runtime, message: Value) {
    let Some(id) = message.get("id").map(id_key) else {
        return;
    };
    if let Some(tx) = runtime.pending.lock().await.remove(&id) {
        let _ = tx.send(message);
    }
}

fn id_key(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

async fn write_stdout(runtime: &Runtime, message: &Value) {
    let mut encoded = serde_json::to_string(message).unwrap_or_else(|_| "{}".into());
    encoded.push('\n');
    let mut out = runtime.stdout.lock().await;
    let _ = out.write_all(encoded.as_bytes()).await;
    let _ = out.flush().await;
}

async fn handle_rpc(runtime: &Arc<Runtime>, message: &Value) -> Value {
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    let params = message.get("params").cloned().unwrap_or(json!({}));
    match method {
        "initialize" => {
            runtime
                .form_elicitation
                .store(client_supports_form_elicitation(&params), Ordering::SeqCst);
            runtime.native_card.store(
                params
                    .pointer("/capabilities/extensions/io.modelcontextprotocol~1ui/mimeTypes")
                    .and_then(Value::as_array)
                    .is_some_and(|types| types.iter().any(|mime| mime == MIME)),
                Ordering::SeqCst,
            );
            ok(
                id,
                json!({
                    "protocolVersion": params.get("protocolVersion").cloned().unwrap_or(json!("2024-11-05")),
                    "capabilities": {
                        "tools": {},
                        "resources": {},
                        "extensions": {
                            "io.modelcontextprotocol/ui": {
                                "mimeTypes": [MIME]
                            }
                        }
                    },
                    "serverInfo": { "name": "lumos-arcanum", "version": env!("CARGO_PKG_VERSION") }
                }),
            )
        }
        "ping" => ok(id, json!({})),
        "tools/list" => ok(
            id,
            json!({ "tools": tool_list(!runtime.form_elicitation.load(Ordering::SeqCst)) }),
        ),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            ok(id, call_tool(runtime, name, &args).await)
        }
        "resources/list" => ok(
            id,
            json!({
                "resources": [{
                    "uri": CARD_URI,
                    "name": "Lumos Arcanum card",
                    "mimeType": MIME,
                    "_meta": card_resource_meta()
                }]
            }),
        ),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            if uri != CARD_URI {
                return err(id, -32002, "Resource not found.");
            }
            ok(
                id,
                json!({
                    "contents": [{
                        "uri": CARD_URI,
                        "mimeType": MIME,
                        "text": load_card_html(&runtime.helper.card_token),
                        "_meta": card_resource_meta()
                    }]
                }),
            )
        }
        _ => err(id, -32601, "Method not found."),
    }
}

fn client_supports_form_elicitation(params: &Value) -> bool {
    let Some(elicitation) = params.pointer("/capabilities/elicitation") else {
        return false;
    };
    if elicitation
        .as_object()
        .map(|obj| obj.is_empty())
        .unwrap_or(false)
    {
        return true;
    }
    elicitation.get("form").is_some()
}

async fn call_tool(runtime: &Arc<Runtime>, name: &str, args: &Value) -> Value {
    if name.starts_with("lumos_app_") {
        return match require_card_token(&runtime.helper.card_token, args) {
            Ok(()) => match handle_app(
                &runtime.helper.session,
                &runtime.helper.card_token,
                name,
                args,
            )
            .await
            {
                Ok(result) => json!({
                    "content": [{ "type": "text", "text": result.to_string() }]
                }),
                Err(err) => json!({
                    "isError": true,
                    "content": [{ "type": "text", "text": json!({ "error": err.to_string() }).to_string() }]
                }),
            },
            Err(err) => json!({
                "isError": true,
                "content": [{ "type": "text", "text": json!({ "error": err.to_string() }).to_string() }]
            }),
        };
    }

    match name {
        "lumos_status" => {
            let status = model_status(runtime.helper.session.status().await);
            model_text(&status.to_string(), status)
        }
        "lumos_lock" => {
            let status = model_status(runtime.helper.session.lock().await);
            model_text(&status.to_string(), status)
        }
        "lumos_list" => list_secrets(runtime, args).await,
        "lumos_unlock" => unlock_vault_tool(runtime, args).await,
        "lumos_request_secret" => request_secret(runtime, args).await,
        "lumos_reveal" => reveal_secret(runtime, args).await,
        "lumos_replace" => replace_secret(runtime, args).await,
        "lumos_delete" => delete_secret(runtime, args).await,
        "lumos_request_otp" => request_otp(runtime, args).await,
        "lumos_login" => login(runtime, args).await,
        _ => json!({
            "isError": true,
            "content": [{ "type": "text", "text": "Unknown tool." }]
        }),
    }
}

async fn list_secrets(runtime: &Runtime, args: &Value) -> Value {
    if runtime
        .helper
        .session
        .status()
        .await
        .get("vault")
        .and_then(Value::as_str)
        != Some("unlocked")
    {
        if runtime.form_elicitation.load(Ordering::SeqCst) {
            if let Err(err) =
                ensure_unlocked(runtime, "Unlock the vault to list secret names.").await
            {
                return model_text(&err, json!({ "status": "locked" }));
            }
        } else {
            return open_card(
                runtime,
                json!({ "mode": "unlock", "reason": "Unlock the vault to list secret names." }),
                "Unlock card opened.",
            )
            .await;
        }
    }
    let detailed = args["detailed"] == true;
    match runtime
        .helper
        .session
        .public_listing(args["name"].as_str(), args["site"].as_str(), detailed)
        .await
    {
        Ok(listing) => {
            // Keep the original array and structured items for clients requesting details.
            let text = if detailed {
                &listing["items"]
            } else {
                &listing
            };
            model_text(&text.to_string(), listing)
        }
        Err(err) => model_text(&err.to_string(), json!({})),
    }
}

async fn unlock_vault_tool(runtime: &Runtime, args: &Value) -> Value {
    let reason = args
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("Unlock the vault.");
    if runtime.form_elicitation.load(Ordering::SeqCst) {
        return match ensure_unlocked(runtime, reason).await {
            Ok(status) => {
                let status = model_status(status);
                model_text(&status.to_string(), status)
            }
            Err(err) => model_text(&err, json!({ "status": "locked" })),
        };
    }
    open_card(
        runtime,
        json!({ "mode": "unlock", "reason": reason }),
        "Unlock card opened.",
    )
    .await
}

async fn request_secret(runtime: &Runtime, args: &Value) -> Value {
    let kind = args.get("kind").and_then(Value::as_str).unwrap_or("secret");
    let site = args.get("site").and_then(Value::as_str);
    let label = args.get("label").and_then(Value::as_str);
    let name = secret_name(kind, args, site, label);
    if runtime.form_elicitation.load(Ordering::SeqCst) {
        if let Err(err) = ensure_unlocked(runtime, "Unlock the vault to save a secret.").await {
            return model_text(&err, json!({ "status": "locked" }));
        }
        return match elicit_save(runtime, args, &name, kind, site, label, false).await {
            Ok(result) => model_text(&result.to_string(), result),
            Err(err) => model_text(&err, json!({ "status": "cancelled" })),
        };
    }
    open_card(
        runtime,
        json!({
            "mode": "save",
            "name": if name.is_empty() { Value::Null } else { json!(name) },
            "reason": args.get("reason").cloned().unwrap_or(json!("Save a secret.")),
            "kind": kind,
            "site": site,
            "label": label,
            "envFile": args.get("envFile").cloned().unwrap_or(Value::Null),
        }),
        "Save card opened.",
    )
    .await
}

async fn reveal_secret(runtime: &Runtime, args: &Value) -> Value {
    let secret = args.get("name").and_then(Value::as_str).unwrap_or("");
    let reason = args
        .get("reason")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("Reveal {secret}"));
    if runtime.form_elicitation.load(Ordering::SeqCst) {
        if let Err(err) = ensure_unlocked(runtime, "Unlock the vault to reveal a secret.").await {
            return model_text(&err, json!({ "status": "locked" }));
        }
        return match elicit_reveal(runtime, secret, &reason).await {
            Ok(result) => model_text(&result.to_string(), result),
            Err(err) => model_text(&err, json!({ "status": "cancelled" })),
        };
    }
    open_card(
        runtime,
        json!({ "mode": "reveal", "name": secret, "reason": reason }),
        "Reveal card opened.",
    )
    .await
}

async fn replace_secret(runtime: &Runtime, args: &Value) -> Value {
    let secret = args.get("name").and_then(Value::as_str).unwrap_or("");
    let reason = args
        .get("reason")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("Replace {secret}"));
    let kind = args.get("kind").and_then(Value::as_str).unwrap_or("secret");
    if runtime.form_elicitation.load(Ordering::SeqCst) {
        if let Err(err) = ensure_unlocked(runtime, "Unlock the vault to replace a secret.").await {
            return model_text(&err, json!({ "status": "locked" }));
        }
        if !runtime
            .helper
            .session
            .contains_name(secret)
            .await
            .unwrap_or(false)
        {
            return model_text(
                "Secret not found.",
                json!({ "status": "missing", "name": secret }),
            );
        }
        return match elicit_save(runtime, args, secret, kind, None, None, true).await {
            Ok(result) => model_text(&result.to_string(), result),
            Err(err) => model_text(&err, json!({ "status": "cancelled" })),
        };
    }
    open_card(
        runtime,
        json!({ "mode": "replace", "name": secret, "reason": reason, "kind": kind }),
        "Replace card opened.",
    )
    .await
}

async fn delete_secret(runtime: &Runtime, args: &Value) -> Value {
    let secret = args.get("name").and_then(Value::as_str).unwrap_or("");
    let reason = args
        .get("reason")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("Delete {secret}"));
    if runtime.form_elicitation.load(Ordering::SeqCst) {
        if let Err(err) = ensure_unlocked(runtime, "Unlock the vault to delete a secret.").await {
            return model_text(&err, json!({ "status": "locked" }));
        }
        return match elicit_delete(runtime, secret, &reason).await {
            Ok(result) => model_text(&result.to_string(), result),
            Err(err) => model_text(&err, json!({ "status": "cancelled" })),
        };
    }
    open_card(
        runtime,
        json!({ "mode": "delete", "name": secret, "reason": reason }),
        "Delete card opened.",
    )
    .await
}

async fn request_otp(runtime: &Runtime, args: &Value) -> Value {
    let reason = args
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("Enter the one-time code.");
    let secret = args.get("name").and_then(Value::as_str).unwrap_or("otp");
    if runtime.form_elicitation.load(Ordering::SeqCst) {
        return match elicit_otp(runtime, secret, reason).await {
            Ok(result) => model_text(&result.to_string(), result),
            Err(err) => model_text(&err, json!({ "status": "cancelled" })),
        };
    }
    open_card(
        runtime,
        json!({ "mode": "otp", "name": secret, "reason": reason, "kind": "otp" }),
        "Code card opened.",
    )
    .await
}

async fn login(runtime: &Runtime, args: &Value) -> Value {
    if runtime
        .helper
        .session
        .status()
        .await
        .get("vault")
        .and_then(Value::as_str)
        != Some("unlocked")
    {
        if runtime.form_elicitation.load(Ordering::SeqCst) {
            if let Err(err) = ensure_unlocked(runtime, "Unlock the vault to log in.").await {
                return model_text(&err, json!({ "status": "locked" }));
            }
        } else {
            return open_card(
                runtime,
                json!({ "mode": "unlock", "reason": "Unlock the vault to log in." }),
                "Unlock card opened.",
            )
            .await;
        }
    }
    let url = args.get("url").and_then(Value::as_str).unwrap_or("");
    let site = normalize_site(url);
    let mut login_id = args
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if login_id.is_empty() {
        let matches = runtime
            .helper
            .session
            .find_logins(&site)
            .await
            .unwrap_or_default();
        if let Some(label) = args.get("label").and_then(Value::as_str) {
            login_id = login_name(&site, Some(label)).unwrap_or_default();
        } else if matches.len() == 1 {
            login_id = matches[0]
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
        } else if matches.is_empty() {
            let generated =
                login_name(&site, args.get("label").and_then(Value::as_str)).unwrap_or_default();
            if runtime.form_elicitation.load(Ordering::SeqCst) {
                return match elicit_save(
                    runtime,
                    &json!({
                        "reason": format!("Save a login for {site}"),
                        "kind": "login",
                        "site": site,
                        "label": args.get("label").cloned().unwrap_or(Value::Null),
                    }),
                    &generated,
                    "login",
                    Some(&site),
                    args.get("label").and_then(Value::as_str),
                    false,
                )
                .await
                {
                    Ok(result) => model_text(&result.to_string(), result),
                    Err(err) => model_text(&err, json!({ "status": "cancelled" })),
                };
            }
            return open_card(
                runtime,
                json!({
                    "mode": "save",
                    "kind": "login",
                    "site": site,
                    "label": args.get("label").cloned().unwrap_or(Value::Null),
                    "name": generated,
                    "reason": format!("Save a login for {site}"),
                }),
                "Login card opened.",
            )
            .await;
        } else {
            return model_text(
                "Several saved accounts exist for this site. Ask the user which account label to use.",
                json!({ "status": "need_label", "accounts": matches }),
            );
        }
    }
    let entry = match runtime.helper.session.get_login(&login_id).await {
        Ok(entry) => entry,
        Err(_) => {
            return model_text(
                &json!({ "status": "failed", "ok": false, "detail": "Saved login not found." })
                    .to_string(),
                json!({ "status": "failed", "ok": false }),
            )
        }
    };
    let username = entry
        .get("username")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let password = entry
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let session = runtime.helper.session.clone();
    let result = fill_login(url, &username, &password, || {
        let session = session.clone();
        async move {
            if runtime.form_elicitation.load(Ordering::SeqCst) {
                elicit_otp(runtime, "otp", "Enter the one-time code for this login.")
                    .await
                    .ok()?;
                return session.take_otp().await;
            }
            let pending = session
                .open_request(json!({
                    "mode": "otp",
                    "name": "otp",
                    "reason": "Enter the one-time code for this login.",
                    "kind": "otp"
                }))
                .await
                .ok()?;
            let id = pending.get("id").and_then(Value::as_str)?.to_string();
            session.wait(&id).await;
            session.take_otp().await
        }
    })
    .await;
    model_text(
        &json!({
            "status": result.get("status").cloned().unwrap_or(Value::Null),
            "ok": result.get("ok").cloned().unwrap_or(json!(false)),
            "detail": result.get("detail").cloned().unwrap_or(Value::Null),
        })
        .to_string(),
        result,
    )
}

fn secret_name(kind: &str, args: &Value, site: Option<&str>, label: Option<&str>) -> String {
    if kind == "login" {
        match args.get("name").and_then(Value::as_str) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => login_name(site.unwrap_or(""), label).unwrap_or_default(),
        }
    } else {
        args.get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }
}

async fn ensure_unlocked(runtime: &Runtime, reason: &str) -> Result<Value, String> {
    let status = runtime.helper.session.status().await;
    match status.get("vault").and_then(Value::as_str) {
        Some("unlocked") => Ok(status),
        Some("missing") => elicit_create_vault(runtime, reason).await,
        _ => elicit_unlock(runtime, reason).await,
    }
}

async fn elicit_create_vault(runtime: &Runtime, reason: &str) -> Result<Value, String> {
    let content = elicit_form(
        runtime,
        &format!("{reason}\nCreate a vault password. It stays on this form and never enters the chat transcript as a model-visible value."),
        json!({
            "type": "object",
            "properties": {
                "password": { "type": "string", "title": "Vault password", "minLength": 8 },
                "confirm": { "type": "string", "title": "Confirm password", "minLength": 8 }
            },
            "required": ["password", "confirm"]
        }),
    )
    .await?;
    let password = content
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or("");
    let confirm = content.get("confirm").and_then(Value::as_str).unwrap_or("");
    if password != confirm {
        return Err("Passwords do not match.".into());
    }
    runtime
        .helper
        .session
        .create(password)
        .await
        .map_err(|err| err.to_string())
}

async fn elicit_unlock(runtime: &Runtime, reason: &str) -> Result<Value, String> {
    let content = elicit_form(
        runtime,
        &format!("{reason}\nEnter the vault password on this form. The model will not see it."),
        json!({
            "type": "object",
            "properties": {
                "password": { "type": "string", "title": "Vault password", "minLength": 1 }
            },
            "required": ["password"]
        }),
    )
    .await?;
    let password = content
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or("");
    runtime
        .helper
        .session
        .unlock(password)
        .await
        .map_err(|_| "Could not unlock the vault.".to_string())
}

async fn elicit_save(
    runtime: &Runtime,
    args: &Value,
    name: &str,
    kind: &str,
    site: Option<&str>,
    label: Option<&str>,
    replace: bool,
) -> Result<Value, String> {
    let reason = args
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or(if replace {
            "Replace a secret."
        } else {
            "Save a secret."
        });
    let mut properties = json!({
        "name": { "type": "string", "title": "Name", "minLength": 1 }
    });
    let mut required = vec![json!("name")];
    if kind == "login" {
        properties["site"] = json!({ "type": "string", "title": "Site" });
        properties["label"] = json!({ "type": "string", "title": "Account label" });
        properties["username"] = json!({ "type": "string", "title": "Login", "minLength": 1 });
        properties["password"] = json!({ "type": "string", "title": "Password", "minLength": 1 });
        required.push(json!("username"));
        required.push(json!("password"));
    } else {
        properties["value"] = json!({ "type": "string", "title": "Value", "minLength": 1 });
        required.push(json!("value"));
    }
    if replace {
        if let Some(obj) = properties.as_object_mut() {
            obj.remove("name");
        }
        required.retain(|item| item.as_str() != Some("name"));
    }
    if let Some(obj) = properties.as_object_mut() {
        if !replace && !name.is_empty() {
            obj.get_mut("name").unwrap()["default"] = json!(name);
        }
        if let Some(site) = site {
            if let Some(field) = obj.get_mut("site") {
                field["default"] = json!(site);
            }
        }
        if let Some(label) = label {
            if let Some(field) = obj.get_mut("label") {
                field["default"] = json!(label);
            }
        }
    }
    let mut message =
        format!("{reason}\nType the secret on this form. The model will not see the value.");
    let content = loop {
        let content = elicit_form(
            runtime,
            &message,
            json!({
                "type": "object",
                "properties": properties,
                "required": required
            }),
        )
        .await?;
        let mut content = content;
        if replace {
            if let Some(obj) = content.as_object_mut() {
                obj.insert("name".into(), json!(name));
            }
        }
        let chosen = content
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(name);
        match assert_name(chosen) {
            Ok(_) => break content,
            Err(err) => {
                message = format!(
                    "{err}\nType the secret on this form. The model will not see the value."
                );
            }
        }
    };
    let pending = runtime
        .helper
        .session
        .open_request(json!({
            "mode": if replace { "replace" } else { "save" },
            "name": content.get("name").cloned().unwrap_or(json!(name)),
            "reason": reason,
            "kind": kind,
            "site": content.get("site").cloned().or_else(|| site.map(|s| json!(s))).unwrap_or(Value::Null),
            "label": content.get("label").cloned().or_else(|| label.map(|s| json!(s))).unwrap_or(Value::Null),
            "envFile": args.get("envFile").cloned().unwrap_or(Value::Null),
        }))
        .await
        .map_err(|err| err.to_string())?;
    let id = pending
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let saved = match runtime.helper.session.save_from_card(&id, &content).await {
        Ok(saved) => saved,
        Err(err) => {
            let _ = runtime.helper.session.cancel(&id).await;
            return Err(err.to_string());
        }
    };
    if let Some(env_file) = args
        .get("envFile")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        let secret_name = saved
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| content.get("name").and_then(Value::as_str))
            .unwrap_or("");
        let (_kind, value) = runtime
            .helper
            .session
            .secret_value(secret_name)
            .await
            .map_err(|err| err.to_string())?;
        write_env_value(env_file, secret_name, &value).map_err(|err| err.to_string())?;
    }
    Ok(json!({
        "status": saved.get("status").cloned().unwrap_or(json!("saved")),
        "name": saved.get("name").cloned().unwrap_or(Value::Null),
    }))
}

async fn elicit_reveal(runtime: &Runtime, name: &str, reason: &str) -> Result<Value, String> {
    let confirm = elicit_form(
        runtime,
        &format!("{reason}\nReveal {name} on the next form? The value stays off the model."),
        json!({
            "type": "object",
            "properties": {
                "reveal": { "type": "boolean", "title": "Reveal this secret", "default": true }
            },
            "required": ["reveal"]
        }),
    )
    .await?;
    if !is_true(confirm.get("reveal")) {
        return Ok(json!({ "status": "cancelled", "name": name }));
    }
    let pending = runtime
        .helper
        .session
        .open_request(json!({ "mode": "reveal", "name": name, "reason": reason }))
        .await
        .map_err(|err| err.to_string())?;
    let id = pending.get("id").and_then(Value::as_str).unwrap_or("");
    let revealed = match runtime.helper.session.reveal_from_card(id).await {
        Ok(revealed) => revealed,
        Err(err) => {
            let _ = runtime.helper.session.cancel(id).await;
            return Err(err.to_string());
        }
    };
    let message = if revealed.get("kind").and_then(Value::as_str) == Some("login") {
        format!(
            "Login for {name}\nUsername: {}\nPassword: {}\nClose this form when you are done.",
            revealed
                .get("username")
                .and_then(Value::as_str)
                .unwrap_or(""),
            revealed
                .get("password")
                .and_then(Value::as_str)
                .unwrap_or("")
        )
    } else {
        format!(
            "Secret {name}\n{}\nClose this form when you are done.",
            revealed.get("value").and_then(Value::as_str).unwrap_or("")
        )
    };
    let _ = elicit_form(
        runtime,
        &message,
        json!({
            "type": "object",
            "properties": {
                "done": { "type": "boolean", "title": "I am done", "default": true }
            },
            "required": ["done"]
        }),
    )
    .await;
    let _ = runtime.helper.session.cancel(id).await;
    Ok(json!({ "status": "shown", "name": name }))
}

async fn elicit_delete(runtime: &Runtime, name: &str, reason: &str) -> Result<Value, String> {
    let confirm = elicit_form(
        runtime,
        &format!("{reason}\nDelete {name}?"),
        json!({
            "type": "object",
            "properties": {
                "delete": { "type": "boolean", "title": "Delete this secret", "default": false }
            },
            "required": ["delete"]
        }),
    )
    .await?;
    if !is_true(confirm.get("delete")) {
        return Ok(json!({ "status": "cancelled", "name": name }));
    }
    let pending = runtime
        .helper
        .session
        .open_request(json!({ "mode": "delete", "name": name, "reason": reason }))
        .await
        .map_err(|err| err.to_string())?;
    let id = pending
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    match runtime.helper.session.delete_from_card(&id).await {
        Ok(result) => Ok(result),
        Err(err) => {
            let _ = runtime.helper.session.cancel(&id).await;
            Err(err.to_string())
        }
    }
}

async fn elicit_otp(runtime: &Runtime, name: &str, reason: &str) -> Result<Value, String> {
    let content = elicit_form(
        runtime,
        &format!("{reason}\nEnter the one-time code on this form. The model will not see it."),
        json!({
            "type": "object",
            "properties": {
                "code": { "type": "string", "title": "One-time code", "minLength": 1 }
            },
            "required": ["code"]
        }),
    )
    .await?;
    let code = content.get("code").and_then(Value::as_str).unwrap_or("");
    let pending = runtime
        .helper
        .session
        .open_request(json!({
            "mode": "otp",
            "name": name,
            "reason": reason,
            "kind": "otp"
        }))
        .await
        .map_err(|err| err.to_string())?;
    let id = pending
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    match runtime.helper.session.submit_otp(&id, code).await {
        Ok(result) => Ok(result),
        Err(err) => {
            let _ = runtime.helper.session.cancel(&id).await;
            Err(err.to_string())
        }
    }
}

async fn elicit_form(runtime: &Runtime, message: &str, schema: Value) -> Result<Value, String> {
    let _guard = runtime.elicit_lock.lock().await;
    let id = format!(
        "lumos-elicit-{}",
        runtime.next_id.fetch_add(1, Ordering::SeqCst)
    );
    let (tx, rx) = oneshot::channel();
    runtime.pending.lock().await.insert(id.clone(), tx);
    write_stdout(
        runtime,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "elicitation/create",
            "params": {
                "mode": "form",
                "message": message,
                "requestedSchema": schema
            }
        }),
    )
    .await;
    let response = match tokio::time::timeout(ELICIT_TIMEOUT, rx).await {
        Ok(Ok(response)) => response,
        _ => {
            runtime.pending.lock().await.remove(&id);
            return Err("The form closed without an answer.".into());
        }
    };
    if response.get("error").is_some() {
        return Err("The form was rejected.".into());
    }
    let result = response.get("result").cloned().unwrap_or(json!({}));
    match result.get("action").and_then(Value::as_str) {
        Some("accept") => Ok(result.get("content").cloned().unwrap_or(json!({}))),
        Some("decline") => Err("The form was declined.".into()),
        _ => Err("The form was cancelled.".into()),
    }
}

async fn open_card(runtime: &Runtime, request: Value, message: &str) -> Value {
    // Older hosts don't advertise MCP Apps, so retain both paths for them.
    // Start before creating a pending request: bind failure must not strand a card.
    let fallback = if runtime.native_card.load(Ordering::SeqCst) {
        None
    } else {
        match runtime
            .fallback
            .get_or_try_init(|| {
                start_fallback(
                    runtime.helper.session.clone(),
                    runtime.helper.card_token.clone(),
                )
            })
            .await
        {
            Ok(page) => Some(&page.url),
            Err(_) => {
                return model_text("Could not open the local card.", json!({"status":"failed"}))
            }
        }
    };
    let pending = match runtime.helper.session.open_request(request).await {
        Ok(pending) => pending,
        Err(err) => return model_text(&err.to_string(), json!({ "status": "pending" })),
    };
    let mut extra = json!({ "status": "pending", "pending": model_request(&pending) });
    let mut text = format!(
        "{message} Status: pending. Wait for the in-chat form; never request secrets in chat."
    );
    if let Some(url) = fallback {
        extra["fallback"] = json!(url);
        text.push_str(&format!(" Fallback page: {url}"));
    }
    card_result(&text, extra)
}

fn model_request(request: &Value) -> Value {
    let mut summary = json!({ "status": request["status"], "mode": request["mode"] });
    if request["name"].is_string() {
        summary["name"] = request["name"].clone();
    }
    summary
}

fn model_status(mut status: Value) -> Value {
    if status["pending"].is_object() {
        status["pending"] = model_request(&status["pending"]);
    }
    status
}

fn is_true(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Bool(true))) || value.and_then(Value::as_str) == Some("true")
}

fn model_text(text: &str, extra: Value) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": extra
    })
}

fn card_result(text: &str, extra: Value) -> Value {
    let mut value = model_text(text, extra);
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "_meta".into(),
            json!({
                "ui": { "resourceUri": CARD_URI }
            }),
        );
    }
    value
}

fn card_resource_meta() -> Value {
    json!({
        "ui": {
            "prefersBorder": false,
            "csp": {
                "resourceDomains": ["https://assets.claude.ai"]
            }
        }
    })
}

fn tool_list(include_card: bool) -> Vec<Value> {
    let ui_tool = |name: &str, description: &str, schema: Value| {
        let meta = include_card.then(|| {
            json!({
                "ui": { "resourceUri": CARD_URI, "visibility": ["model", "app"] },
                "ui/resourceUri": CARD_URI
            })
        });
        tool(name, description, schema, meta)
    };
    let mut tools = vec![
        tool(
            "lumos_status",
            "Vault and last card status.",
            json!({ "type": "object", "properties": {} }),
            None,
        ),
        ui_tool(
            "lumos_list",
            "Names by type. Filter by exact name or site; detailed adds public metadata.",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "site": { "type": "string" },
                    "detailed": { "type": "boolean" }
                }
            }),
        ),
        ui_tool(
            "lumos_request_secret",
            "Save a secret or login via private form. Only set envFile if explicitly requested.",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "reason": { "type": "string" },
                    "kind": { "type": "string", "enum": ["secret", "login"] },
                    "site": { "type": "string" },
                    "label": { "type": "string" },
                    "envFile": { "type": "string" }
                },
                "required": ["reason"]
            }),
        ),
        ui_tool(
            "lumos_reveal",
            "Show a secret only to the user on a private form.",
            json!({
                "type": "object",
                "properties": { "name": { "type": "string" }, "reason": { "type": "string" } },
                "required": ["name"]
            }),
        ),
        ui_tool(
            "lumos_replace",
            "Replace a saved secret via private form.",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "reason": { "type": "string" },
                    "kind": { "type": "string", "enum": ["secret", "login"] }
                },
                "required": ["name"]
            }),
        ),
        ui_tool(
            "lumos_delete",
            "Confirm deletion via private form.",
            json!({
                "type": "object",
                "properties": { "name": { "type": "string" }, "reason": { "type": "string" } },
                "required": ["name"]
            }),
        ),
        ui_tool(
            "lumos_request_otp",
            "Collect a one-time code privately; never persisted.",
            json!({
                "type": "object",
                "properties": { "reason": { "type": "string" }, "name": { "type": "string" } },
                "required": ["reason"]
            }),
        ),
        ui_tool(
            "lumos_unlock",
            "Create or unlock the vault via private form.",
            json!({
                "type": "object",
                "properties": { "reason": { "type": "string" } }
            }),
        ),
        tool(
            "lumos_lock",
            "Lock this session.",
            json!({ "type": "object", "properties": {} }),
            None,
        ),
        ui_tool(
            "lumos_login",
            "Use a saved login privately. Returns status, never credentials.",
            json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string" },
                    "name": { "type": "string" },
                    "label": { "type": "string" }
                },
                "required": ["url"]
            }),
        ),
    ];
    if !include_card {
        return tools;
    }
    for (name, description, fields) in [
        ("lumos_app_status", "Card status", &[][..]),
        ("lumos_app_create_vault", "Create vault", &["password"]),
        ("lumos_app_unlock", "Unlock vault", &["password"]),
        (
            "lumos_app_save",
            "Save from card",
            &[
                "id", "name", "kind", "value", "username", "password", "site", "label", "envFile",
            ],
        ),
        ("lumos_app_reveal", "Reveal on card", &["id"]),
        ("lumos_app_delete", "Delete from card", &["id"]),
        ("lumos_app_submit_otp", "Submit code", &["id", "code"]),
        ("lumos_app_cancel", "Close card", &["id"]),
    ] {
        let mut properties = json!({ "cardToken": { "type": "string" } });
        for field in fields {
            properties[*field] = json!({ "type": "string" });
        }
        tools.push(tool(
            name,
            description,
            json!({ "type": "object", "properties": properties }),
            Some(json!({
                "ui": { "resourceUri": CARD_URI, "visibility": ["app"] },
                "ui/resourceUri": CARD_URI
            })),
        ));
    }
    tools
}

fn tool(name: &str, description: &str, schema: Value, meta: Option<Value>) -> Value {
    let mut value = json!({
        "name": name,
        "description": description,
        "inputSchema": schema
    });
    if let Some(meta) = meta {
        value["_meta"] = meta;
    }
    value
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn err(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
