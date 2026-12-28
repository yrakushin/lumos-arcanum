use crate::app::handle_app;
use crate::card::load_card_html;
use crate::error::Result;
use crate::session::Session;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use rand::RngCore;
use serde_json::{json, Value};
use std::net::SocketAddr;
use tokio::net::TcpListener;

#[derive(Clone)]
pub struct Fallback {
    pub port: u16,
    pub url: String,
}

#[derive(Clone)]
struct AppState {
    session: Session,
    card_token: String,
    open_token: String,
    card_cookie: String,
    html: String,
}

pub async fn start_fallback(session: Session, card_token: String) -> Result<Fallback> {
    let open_token = random_hex();
    let card_cookie = random_hex();
    let html = load_card_html(&card_token);
    let state = AppState {
        session,
        card_token,
        open_token: open_token.clone(),
        card_cookie,
        html,
    };
    let app = Router::new()
        .route("/card", get(card_page))
        .route("/api/{name}", post(card_api))
        .with_state(state);
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(Fallback {
        port,
        url: format!("http://127.0.0.1:{port}/card?t={open_token}"),
    })
}

async fn card_page(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    if query.get("t").map(String::as_str) != Some(state.open_token.as_str()) {
        return (StatusCode::FORBIDDEN, "Forbidden").into_response();
    }
    let cookie = format!(
        "lumos={}; HttpOnly; SameSite=Strict; Path=/",
        state.card_cookie
    );
    let mut response = (StatusCode::OK, state.html).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/html; charset=utf-8"),
    );
    if let Ok(value) = header::HeaderValue::from_str(&cookie) {
        headers.insert(header::SET_COOKIE, value);
    }
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

async fn card_api(
    State(state): State<AppState>,
    axum::extract::Path(name): axum::extract::Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !cookie_ok(&headers, &state.card_cookie) {
        return json_response(StatusCode::FORBIDDEN, json!({ "error": "Forbidden" }));
    }
    let parsed: Value = if body.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(value) => value,
            Err(err) => {
                return json_response(StatusCode::BAD_REQUEST, json!({ "error": err.to_string() }))
            }
        }
    };
    if parsed.get("cardToken").and_then(Value::as_str) != Some(state.card_token.as_str()) {
        return json_response(StatusCode::FORBIDDEN, json!({ "error": "Forbidden" }));
    }
    match handle_app(&state.session, &state.card_token, &name, &parsed).await {
        Ok(result) => json_response(StatusCode::OK, result),
        Err(err) => json_response(StatusCode::BAD_REQUEST, json!({ "error": err.to_string() })),
    }
}

fn cookie_ok(headers: &HeaderMap, expected: &str) -> bool {
    headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|raw| {
            raw.split(';')
                .any(|part| part.trim() == format!("lumos={expected}"))
        })
        .unwrap_or(false)
}

fn json_response(status: StatusCode, body: Value) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body.to_string(),
    )
        .into_response()
}

fn random_hex() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}
