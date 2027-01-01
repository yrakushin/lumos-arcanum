use crate::error::{LumosError, Result};
use crate::names::normalize_site;
use crate::paths::vault_path;
use crate::vault::{
    create_unlocked_at, delete_secret, list_public, public_entry, put_secret, save_vault,
    unlock_vault, vault_exists,
};
use rand::RngCore;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{oneshot, Mutex};

const REQUEST_TTL_MS: u64 = 10 * 60 * 1000;

#[derive(Clone)]
pub struct Session {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    key: Option<Vec<u8>>,
    data: Option<Value>,
    pending: Option<Value>,
    waiters: HashMap<String, oneshot::Sender<Value>>,
    otp: Option<Otp>,
}

struct Otp {
    code: String,
    used: bool,
}

impl Session {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                key: None,
                data: None,
                pending: None,
                waiters: HashMap::new(),
                otp: None,
            })),
        }
    }

    pub async fn status(&self) -> Value {
        let inner = self.inner.lock().await;
        json!({
            "vault": vault_state(&inner),
            "pending": inner.pending.as_ref().map(public_request).unwrap_or(Value::Null),
        })
    }

    pub async fn list(&self) -> Result<Vec<Value>> {
        let inner = self.inner.lock().await;
        assert_unlocked(&inner)?;
        Ok(list_public(inner.data.as_ref().unwrap()))
    }

    pub async fn contains_name(&self, name: &str) -> Result<bool> {
        let inner = self.inner.lock().await;
        assert_unlocked(&inner)?;
        Ok(inner.data.as_ref().unwrap()["secrets"].get(name).is_some())
    }

    pub async fn public_listing(
        &self,
        name: Option<&str>,
        site: Option<&str>,
        detailed: bool,
    ) -> Result<Value> {
        let inner = self.inner.lock().await;
        assert_unlocked(&inner)?;
        let secrets = inner.data.as_ref().unwrap()["secrets"]
            .as_object()
            .ok_or_else(|| LumosError::msg("Vault data is invalid."))?;
        let site = site.map(normalize_site);
        let mut items = Vec::new();
        let mut keys = Vec::new();
        let mut logins = Vec::new();
        for (key, entry) in secrets {
            if name.is_some_and(|n| n != key) {
                continue;
            }
            if let Some(host) = &site {
                if !entry["site"]
                    .as_str()
                    .is_some_and(|s| normalize_site(s) == *host)
                {
                    continue;
                }
            }
            if detailed {
                items.push(public_entry(key, entry));
            } else if entry["kind"] == "login" {
                logins.push(key);
            } else {
                keys.push(key);
            }
        }
        if detailed {
            Ok(json!({ "items": items }))
        } else {
            Ok(json!({ "secret": keys, "login": logins }))
        }
    }

    pub async fn create(&self, password: &str) -> Result<Value> {
        let (key, data) = create_unlocked_at(password, &vault_path())?;
        Ok(self.set_unlocked(key, data).await)
    }

    pub async fn unlock(&self, password: &str) -> Result<Value> {
        let (key, data) = unlock_vault(password)?;
        Ok(self.set_unlocked(key, data).await)
    }

    async fn set_unlocked(&self, key: Vec<u8>, data: Value) -> Value {
        let mut inner = self.inner.lock().await;
        inner.key = Some(key);
        inner.data = Some(data);
        json!({
            "vault": vault_state(&inner),
            "pending": inner.pending.as_ref().map(public_request).unwrap_or(Value::Null),
        })
    }

    pub async fn lock(&self) -> Value {
        let mut inner = self.inner.lock().await;
        inner.key = None;
        inner.data = None;
        inner.otp = None;
        json!({
            "vault": vault_state(&inner),
            "pending": inner.pending.as_ref().map(public_request).unwrap_or(Value::Null),
        })
    }

    pub async fn open_request(&self, request: Value) -> Result<Value> {
        let mut inner = self.inner.lock().await;
        if inner
            .pending
            .as_ref()
            .and_then(|p| p.get("status"))
            .and_then(Value::as_str)
            == Some("pending")
        {
            return Err(LumosError::msg(
                "Another Lumos Arcanum card is already open.",
            ));
        }
        let mut pending = request;
        let id = random_id();
        if let Some(obj) = pending.as_object_mut() {
            obj.insert("id".into(), json!(id));
            obj.insert("status".into(), json!("pending"));
            obj.insert("createdAt".into(), json!(now_ms()));
        }
        inner.pending = Some(pending.clone());
        Ok(pending)
    }

    pub async fn wait(&self, id: &str) -> Value {
        self.wait_timeout(id, REQUEST_TTL_MS).await
    }

    pub async fn wait_timeout(&self, id: &str, timeout_ms: u64) -> Value {
        let rx = {
            let mut inner = self.inner.lock().await;
            if let Some(pending) = inner.pending.as_ref() {
                if pending.get("id").and_then(Value::as_str) == Some(id)
                    && pending.get("status").and_then(Value::as_str) != Some("pending")
                {
                    return public_result(pending);
                }
            }
            let (tx, rx) = oneshot::channel();
            inner.waiters.insert(id.to_string(), tx);
            rx
        };
        match tokio::time::timeout(Duration::from_millis(timeout_ms), rx).await {
            Ok(Ok(result)) => result,
            _ => {
                let mut inner = self.inner.lock().await;
                inner.waiters.remove(id);
                if let Some(pending) = inner.pending.as_mut() {
                    if pending.get("id").and_then(Value::as_str) == Some(id)
                        && pending.get("status").and_then(Value::as_str) == Some("pending")
                    {
                        pending["status"] = json!("timeout");
                    }
                    return json!({
                        "status": "timeout",
                        "name": pending.get("name").cloned().unwrap_or(Value::Null),
                    });
                }
                json!({ "status": "timeout", "name": Value::Null })
            }
        }
    }

    pub async fn finish(&self, id: &str, status: &str, extra: Value) -> Result<Value> {
        let mut inner = self.inner.lock().await;
        finish_locked(&mut inner, id, status, extra)
    }

    pub async fn save_from_card(&self, id: &str, payload: &Value) -> Result<Value> {
        let mut inner = self.inner.lock().await;
        assert_unlocked(&inner)?;
        let req = require_pending(&inner, id)?.clone();
        let name = payload
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| req.get("name").and_then(Value::as_str))
            .ok_or_else(|| LumosError::msg("A secret name is required."))?
            .to_string();
        if req.get("mode").and_then(Value::as_str) == Some("replace") {
            let exists = inner
                .data
                .as_ref()
                .and_then(|d| d.get("secrets"))
                .and_then(|s| s.get(&name))
                .is_some();
            if !exists {
                return Err(LumosError::msg("Secret not found."));
            }
        }
        let kind = payload
            .get("kind")
            .and_then(Value::as_str)
            .or_else(|| req.get("kind").and_then(Value::as_str))
            .unwrap_or("secret");
        let entry = if kind == "login" {
            let username = payload
                .get("username")
                .and_then(Value::as_str)
                .unwrap_or("");
            let password = payload
                .get("password")
                .and_then(Value::as_str)
                .unwrap_or("");
            if username.is_empty() || password.is_empty() {
                return Err(LumosError::msg("Login and password are required."));
            }
            json!({
                "kind": "login",
                "username": username,
                "password": password,
                "site": payload.get("site").cloned().or_else(|| req.get("site").cloned()).unwrap_or(Value::Null),
                "label": payload.get("label").cloned().or_else(|| req.get("label").cloned()).unwrap_or(Value::Null),
            })
        } else {
            let value = payload.get("value").and_then(Value::as_str).unwrap_or("");
            if value.is_empty() {
                return Err(LumosError::msg("A value is required."));
            }
            json!({ "kind": "secret", "value": value })
        };
        let key = inner.key.clone().unwrap();
        let data = inner.data.as_mut().unwrap();
        let saved = put_secret(data, &name, entry)?;
        save_vault(&key, data)?;
        finish_locked(
            &mut inner,
            id,
            "saved",
            json!({ "name": name, "saved": saved }),
        )
    }

    pub async fn reveal_from_card(&self, id: &str) -> Result<Value> {
        let inner = self.inner.lock().await;
        assert_unlocked(&inner)?;
        let req = require_pending(&inner, id)?;
        let name = req
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| LumosError::msg("Secret not found."))?;
        let entry = inner
            .data
            .as_ref()
            .and_then(|d| d.get("secrets"))
            .and_then(|s| s.get(name))
            .ok_or_else(|| LumosError::msg("Secret not found."))?;
        if entry.get("kind").and_then(Value::as_str) == Some("login") {
            Ok(json!({
                "name": name,
                "kind": "login",
                "username": entry.get("username").cloned().unwrap_or(json!("")),
                "password": entry.get("password").cloned().unwrap_or(json!("")),
            }))
        } else {
            Ok(json!({
                "name": name,
                "kind": "secret",
                "value": entry.get("value").cloned().unwrap_or(json!("")),
            }))
        }
    }

    pub async fn delete_from_card(&self, id: &str) -> Result<Value> {
        let mut inner = self.inner.lock().await;
        assert_unlocked(&inner)?;
        let req = require_pending(&inner, id)?.clone();
        let name = req
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| LumosError::msg("Secret not found."))?
            .to_string();
        let key = inner.key.clone().unwrap();
        let data = inner.data.as_mut().unwrap();
        delete_secret(data, &name)?;
        save_vault(&key, data)?;
        finish_locked(&mut inner, id, "deleted", json!({ "name": name }))
    }

    pub async fn submit_otp(&self, id: &str, code: &str) -> Result<Value> {
        let mut inner = self.inner.lock().await;
        let req = require_pending(&inner, id)?.clone();
        if req.get("mode").and_then(Value::as_str) != Some("otp") {
            return Err(LumosError::msg("This card is not waiting for a code."));
        }
        if code.is_empty() {
            return Err(LumosError::msg("A code is required."));
        }
        inner.otp = Some(Otp {
            code: code.to_string(),
            used: false,
        });
        let name = req.get("name").cloned().unwrap_or(json!("otp"));
        finish_locked(&mut inner, id, "otp", json!({ "name": name }))
    }

    pub async fn take_otp(&self) -> Option<String> {
        let mut inner = self.inner.lock().await;
        match inner.otp.as_mut() {
            Some(otp) if !otp.used => {
                otp.used = true;
                let code = otp.code.clone();
                inner.otp = None;
                Some(code)
            }
            _ => None,
        }
    }

    pub async fn cancel(&self, id: &str) -> Result<Value> {
        let mut inner = self.inner.lock().await;
        let mode = inner
            .pending
            .as_ref()
            .filter(|p| p.get("id").and_then(Value::as_str) == Some(id))
            .and_then(|p| p.get("mode"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if mode == "reveal" {
            finish_locked(&mut inner, id, "shown", json!({}))
        } else {
            finish_locked(&mut inner, id, "cancelled", json!({}))
        }
    }

    pub async fn get_login(&self, name: &str) -> Result<Value> {
        let inner = self.inner.lock().await;
        assert_unlocked(&inner)?;
        let entry = inner
            .data
            .as_ref()
            .and_then(|d| d.get("secrets"))
            .and_then(|s| s.get(name))
            .cloned()
            .ok_or_else(|| LumosError::msg("Saved login not found."))?;
        if entry.get("kind").and_then(Value::as_str) != Some("login") {
            return Err(LumosError::msg("Saved login not found."));
        }
        Ok(entry)
    }

    pub async fn find_logins(&self, site: &str) -> Result<Vec<Value>> {
        let inner = self.inner.lock().await;
        assert_unlocked(&inner)?;
        let mut out = Vec::new();
        if let Some(secrets) = inner
            .data
            .as_ref()
            .and_then(|d| d.get("secrets"))
            .and_then(Value::as_object)
        {
            for (name, entry) in secrets {
                if entry.get("kind").and_then(Value::as_str) == Some("login")
                    && (site.is_empty() || entry.get("site").and_then(Value::as_str) == Some(site))
                {
                    out.push(json!({
                        "name": name,
                        "label": entry.get("label").cloned().unwrap_or(Value::Null),
                        "site": entry.get("site").cloned().unwrap_or(Value::Null),
                    }));
                }
            }
        }
        Ok(out)
    }

    pub async fn secret_value(&self, name: &str) -> Result<(String, String)> {
        let inner = self.inner.lock().await;
        assert_unlocked(&inner)?;
        let entry = inner
            .data
            .as_ref()
            .and_then(|d| d.get("secrets"))
            .and_then(|s| s.get(name))
            .ok_or_else(|| LumosError::msg("Secret not found."))?;
        if entry.get("kind").and_then(Value::as_str) == Some("login") {
            Ok((
                "login".into(),
                entry
                    .get("password")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            ))
        } else {
            Ok((
                "secret".into(),
                entry
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            ))
        }
    }

    pub async fn pending_id(&self) -> Option<String> {
        let inner = self.inner.lock().await;
        inner
            .pending
            .as_ref()
            .and_then(|p| p.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    pub async fn pending_mode(&self) -> Option<String> {
        let inner = self.inner.lock().await;
        inner
            .pending
            .as_ref()
            .filter(|p| p.get("status").and_then(Value::as_str) == Some("pending"))
            .and_then(|p| p.get("mode"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

fn vault_state(inner: &Inner) -> &'static str {
    if !vault_exists() {
        "missing"
    } else if inner.key.is_some() {
        "unlocked"
    } else {
        "locked"
    }
}

fn assert_unlocked(inner: &Inner) -> Result<()> {
    if inner.key.is_none() || inner.data.is_none() {
        Err(LumosError::msg("Vault is locked."))
    } else {
        Ok(())
    }
}

fn require_pending<'a>(inner: &'a Inner, id: &str) -> Result<&'a Value> {
    match inner.pending.as_ref() {
        Some(pending)
            if pending.get("id").and_then(Value::as_str) == Some(id)
                && pending.get("status").and_then(Value::as_str) == Some("pending") =>
        {
            Ok(pending)
        }
        _ => Err(LumosError::msg("No matching card request.")),
    }
}

fn finish_locked(inner: &mut Inner, id: &str, status: &str, extra: Value) -> Result<Value> {
    let pending = inner
        .pending
        .as_mut()
        .filter(|p| p.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| LumosError::msg("No matching card request."))?;
    pending["status"] = json!(status);
    if let Some(extra_obj) = extra.as_object() {
        for (k, v) in extra_obj {
            pending[k] = v.clone();
        }
    }
    let result = public_result(pending);
    if let Some(waiter) = inner.waiters.remove(id) {
        let _ = waiter.send(result.clone());
    }
    Ok(result)
}

fn public_request(req: &Value) -> Value {
    json!({
        "id": req.get("id").cloned().unwrap_or(Value::Null),
        "mode": req.get("mode").cloned().unwrap_or(Value::Null),
        "name": req.get("name").cloned().unwrap_or(Value::Null),
        "reason": req.get("reason").cloned().unwrap_or(Value::Null),
        "kind": req.get("kind").cloned().unwrap_or(json!("secret")),
        "site": req.get("site").cloned().unwrap_or(Value::Null),
        "label": req.get("label").cloned().unwrap_or(Value::Null),
        "envFile": req.get("envFile").cloned().unwrap_or(Value::Null),
        "status": req.get("status").cloned().unwrap_or(Value::Null),
    })
}

fn public_result(req: &Value) -> Value {
    json!({
        "status": req.get("status").cloned().unwrap_or(Value::Null),
        "name": req.get("name").cloned().unwrap_or(Value::Null),
        "kind": req.get("kind").cloned().unwrap_or(Value::Null),
        "envFile": req.get("envFile").cloned().unwrap_or(Value::Null),
        "wroteEnv": req.get("wroteEnv").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn random_id() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}
