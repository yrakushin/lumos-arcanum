mod common;

use common::{card_token_from, IsolatedHome};
use lumos_arcanum::fallback::start_fallback;
use lumos_arcanum::session::Session;
use serde_json::json;
use std::fs;

#[tokio::test]
async fn card_save_keeps_the_secret_out_of_model_visible_status() {
    let home = IsolatedHome::new();
    let session = Session::new();
    session.create("correct horse").await.unwrap();
    let pending = session
        .open_request(json!({
            "mode": "save",
            "name": "api-key",
            "reason": "Need a key",
            "kind": "secret",
        }))
        .await
        .unwrap();
    let id = pending["id"].as_str().unwrap().to_string();
    let waiter = {
        let session = session.clone();
        let id = id.clone();
        tokio::spawn(async move { session.wait_timeout(&id, 2000).await })
    };
    session
        .save_from_card(
            &id,
            &json!({ "name": "api-key", "kind": "secret", "value": "dummy-test-value" }),
        )
        .await
        .unwrap();
    let result = waiter.await.unwrap();
    let visible = json!({
        "result": result,
        "status": session.status().await,
        "list": session.list().await.unwrap(),
    })
    .to_string();
    assert!(!visible.contains("dummy-test-value"));
    assert_eq!(result["status"], "saved");
    assert_eq!(session.status().await["pending"]["status"], "saved");
    let vault = fs::read_to_string(home.path().join("vault")).unwrap();
    assert!(!vault.contains("dummy-test-value"));
}

#[tokio::test]
async fn two_sessions_do_not_share_unlock_or_pending_cards() {
    let _home = IsolatedHome::new();
    let first = Session::new();
    first.create("correct horse").await.unwrap();
    let pending = first
        .open_request(json!({
            "mode": "save",
            "name": "token",
            "kind": "secret",
            "reason": "save",
        }))
        .await
        .unwrap();
    first
        .save_from_card(
            pending["id"].as_str().unwrap(),
            &json!({ "name": "token", "kind": "secret", "value": "dummy-test-value" }),
        )
        .await
        .unwrap();

    let second = Session::new();
    assert_eq!(second.status().await["vault"], "locked");
    assert!(second.list().await.is_err());
    assert!(second.status().await["pending"].is_null());

    first.lock().await;
    second.unlock("correct horse").await.unwrap();
    let listed = second.list().await.unwrap();
    assert_eq!(listed[0]["name"], "token");
    assert!(listed[0].get("value").is_none());
    assert!(!serde_json::to_string(&listed)
        .unwrap()
        .contains("dummy-test-value"));
}

#[tokio::test]
async fn compact_and_detailed_lists_filter_logins_without_credentials() {
    let _home = IsolatedHome::new();
    let session = Session::new();
    session.create("correct horse").await.unwrap();
    for (name, site) in [("one", "Example.org"), ("two", "other.example.org")] {
        let req = session
            .open_request(json!({"mode":"save","name":name,"site":site,"kind":"login"}))
            .await
            .unwrap();
        session
            .save_from_card(
                req["id"].as_str().unwrap(),
                &json!({"username":"private-user","password":"private-password"}),
            )
            .await
            .unwrap();
    }
    session.lock().await;
    assert!(session.public_listing(None, None, false).await.is_err());
    session.unlock("correct horse").await.unwrap();
    let site = Some("https://example.org/login");
    assert_eq!(
        session.public_listing(None, site, false).await.unwrap(),
        json!({"login":["one"],"secret":[]})
    );
    assert_eq!(
        session
            .public_listing(Some("two"), site, true)
            .await
            .unwrap(),
        json!({"items":[]})
    );
    let details = session
        .public_listing(Some("one"), site, true)
        .await
        .unwrap();
    assert_eq!(details["items"][0]["hasUsername"], true);
    assert!(!details.to_string().contains("private-"));
}

#[tokio::test]
async fn fallback_page_requires_the_open_token_and_keeps_secrets_off_status() {
    let _home = IsolatedHome::new();
    let session = Session::new();
    let card_token = "test-card-token".to_string();
    let fallback = start_fallback(session.clone(), card_token.clone())
        .await
        .unwrap();
    let client = reqwest::Client::builder()
        .cookie_store(true)
        .build()
        .unwrap();

    let denied = client
        .get(format!("http://127.0.0.1:{}/card?t=nope", fallback.port))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 403);

    let page = client.get(&fallback.url).send().await.unwrap();
    assert_eq!(page.status(), 200);
    let cookie = page
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(cookie.contains("lumos="));
    let html = page.text().await.unwrap();
    assert!(html.contains("Lumos Arcanum"));
    assert!(!html.contains("window.LumosMcp={"));
    assert!(!html.contains("dummy-test-value"));
    let page_token = card_token_from(&html);
    assert_eq!(page_token, card_token);

    let blocked = reqwest::Client::new()
        .post(format!(
            "http://127.0.0.1:{}/api/lumos_app_status",
            fallback.port
        ))
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), 403);

    let no_card_token = client
        .post(format!(
            "http://127.0.0.1:{}/api/lumos_app_status",
            fallback.port
        ))
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(no_card_token.status(), 403);

    client
        .post(format!(
            "http://127.0.0.1:{}/api/lumos_app_create_vault",
            fallback.port
        ))
        .header("content-type", "application/json")
        .body(json!({ "password": "correct horse", "cardToken": card_token }).to_string())
        .send()
        .await
        .unwrap();
    let pending = session
        .open_request(json!({
            "mode": "save",
            "name": "token",
            "kind": "secret",
            "reason": "save",
        }))
        .await
        .unwrap();
    client
        .post(format!(
            "http://127.0.0.1:{}/api/lumos_app_save",
            fallback.port
        ))
        .header("content-type", "application/json")
        .body(
            json!({
                "id": pending["id"],
                "name": "token",
                "kind": "secret",
                "value": "dummy-test-value",
                "cardToken": card_token
            })
            .to_string(),
        )
        .send()
        .await
        .unwrap();
    let status = client
        .post(format!(
            "http://127.0.0.1:{}/api/lumos_app_status",
            fallback.port
        ))
        .header("content-type", "application/json")
        .body(json!({ "cardToken": card_token }).to_string())
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!status.contains("dummy-test-value"));
}
