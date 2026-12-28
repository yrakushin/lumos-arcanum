use crate::envfile::write_env_value;
use crate::error::{LumosError, Result};
use crate::session::Session;
use serde_json::{json, Value};

pub async fn handle_app(
    session: &Session,
    card_token: &str,
    name: &str,
    body: &Value,
) -> Result<Value> {
    require_card_token(card_token, body)?;
    match name {
        "lumos_app_status" => Ok(session.status().await),
        "lumos_app_create_vault" => {
            let password = require_password(body)?;
            let status = session.create(password).await?;
            finish_unlock(session).await;
            Ok(status)
        }
        "lumos_app_unlock" => {
            let password = require_password(body)?;
            let status = session.unlock(password).await?;
            finish_unlock(session).await;
            Ok(status)
        }
        "lumos_app_save" => {
            let id = body.get("id").and_then(Value::as_str).unwrap_or("");
            let result = session.save_from_card(id, body).await?;
            if let Some(env_file) = body
                .get("envFile")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                let secret_name = result
                    .get("name")
                    .and_then(Value::as_str)
                    .or_else(|| body.get("name").and_then(Value::as_str))
                    .unwrap_or("");
                let (_kind, value) = session.secret_value(secret_name).await?;
                write_env_value(env_file, secret_name, &value)?;
            }
            Ok(json!({
                "status": result.get("status").cloned().unwrap_or(json!("saved")),
                "name": result.get("name").cloned().unwrap_or(Value::Null),
            }))
        }
        "lumos_app_reveal" => {
            let id = body.get("id").and_then(Value::as_str).unwrap_or("");
            session.reveal_from_card(id).await
        }
        "lumos_app_delete" => {
            let id = body.get("id").and_then(Value::as_str).unwrap_or("");
            session.delete_from_card(id).await
        }
        "lumos_app_submit_otp" => {
            let id = body.get("id").and_then(Value::as_str).unwrap_or("");
            let code = body.get("code").and_then(Value::as_str).unwrap_or("");
            session.submit_otp(id, code).await
        }
        "lumos_app_cancel" => {
            let id = body.get("id").and_then(Value::as_str).unwrap_or("");
            session.cancel(id).await
        }
        _ => Err(LumosError::msg("Unknown card action.")),
    }
}

pub fn require_card_token(card_token: &str, body: &Value) -> Result<()> {
    if body.get("cardToken").and_then(Value::as_str) == Some(card_token) {
        Ok(())
    } else {
        Err(LumosError::msg("Card action rejected."))
    }
}

fn require_password(body: &Value) -> Result<&str> {
    match body.get("password").and_then(Value::as_str) {
        Some(password) if !password.is_empty() => Ok(password),
        _ => Err(LumosError::msg("Password is required.")),
    }
}

async fn finish_unlock(session: &Session) {
    if session.pending_mode().await.as_deref() == Some("unlock") {
        if let Some(id) = session.pending_id().await {
            let _ = session.finish(&id, "unlocked", json!({})).await;
        }
    }
}
