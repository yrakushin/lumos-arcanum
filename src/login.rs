use crate::names::normalize_site;
use chromiumoxide::browser::{Browser, BrowserConfig};
use futures::StreamExt;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

const SSO_HOSTS: &[&str] = &[
    "accounts.google.com",
    "login.microsoftonline.com",
    "appleid.apple.com",
    "github.com",
    "login.live.com",
];

pub async fn fill_login<F, Fut>(
    url: &str,
    username: &str,
    password: &str,
    mut request_otp: F,
) -> Value
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    let config = match browser_config() {
        Ok(config) => config,
        Err(_) => {
            return json!({
                "ok": false,
                "status": "saved_only",
                "detail": "Could not start a local browser.",
            })
        }
    };
    let launched = Browser::launch(config).await;
    let (mut browser, mut handler) = match launched {
        Ok(pair) => pair,
        Err(_) => {
            return json!({
                "ok": false,
                "status": "saved_only",
                "detail": "Could not start a local browser.",
            })
        }
    };
    let handle = tokio::spawn(async move {
        while let Some(event) = handler.next().await {
            if event.is_err() {
                break;
            }
        }
    });

    let result = run_login(&browser, url, username, password, &mut request_otp).await;
    let _ = browser.close().await;
    handle.abort();
    result
}

async fn run_login<F, Fut>(
    browser: &Browser,
    url: &str,
    username: &str,
    password: &str,
    request_otp: &mut F,
) -> Value
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    let page = match browser.new_page(url).await {
        Ok(page) => page,
        Err(_) => {
            return json!({
                "ok": false,
                "status": "failed",
                "detail": "Login could not be completed.",
            })
        }
    };
    let _ = page.wait_for_navigation().await;
    let current = page
        .url()
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| url.to_string());
    let host = normalize_site(&current);
    if SSO_HOSTS
        .iter()
        .any(|item| host == *item || host.ends_with(&format!(".{item}")))
    {
        return json!({
            "ok": false,
            "status": "needs_manual",
            "detail": "This login needs a manual SSO, passkey, or captcha step.",
        });
    }

    let _ = fill_first(
        &page,
        r#"input[type="email"], input[name*="user" i], input[name*="login" i], input[autocomplete="username"], input[type="text"]"#,
        username,
    )
    .await;
    let _ = fill_first(&page, r#"input[type="password"]"#, password).await;
    if let Ok(submit) = page
        .find_element(r#"button[type="submit"], input[type="submit"]"#)
        .await
    {
        let _ = submit.click().await;
    } else if let Ok(pass) = page.find_element(r#"input[type="password"]"#).await {
        let _ = pass.press_key("Enter").await;
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;

    if let Ok(otp_field) = page
        .find_element(
            r#"input[autocomplete="one-time-code"], input[name*="otp" i], input[name*="code" i]"#,
        )
        .await
    {
        let code = request_otp().await;
        let Some(code) = code else {
            return json!({
                "ok": false,
                "status": "needs_otp",
                "detail": "A one-time code is required.",
            });
        };
        let _ = otp_field.click().await;
        let _ = otp_field.type_str(&code).await;
        if let Ok(submit) = page
            .find_element(r#"button[type="submit"], input[type="submit"]"#)
            .await
        {
            let _ = submit.click().await;
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }

    let still_password = page.find_element(r#"input[type="password"]"#).await.is_ok();
    let next = page.url().await.ok().flatten().unwrap_or_default();
    let next_host = normalize_site(&next);
    if still_password && next_host == host {
        json!({
            "ok": false,
            "status": "failed",
            "detail": "The site still shows a login form.",
        })
    } else {
        json!({ "ok": true, "status": "logged_in" })
    }
}

async fn fill_first(page: &chromiumoxide::Page, selector: &str, value: &str) -> Result<(), ()> {
    let element = page.find_element(selector).await.map_err(|_| ())?;
    element.click().await.map_err(|_| ())?;
    element.type_str(value).await.map_err(|_| ())?;
    Ok(())
}

fn browser_config() -> std::result::Result<BrowserConfig, String> {
    let mut builder = BrowserConfig::builder();
    if let Some(path) = chrome_path() {
        builder = builder.chrome_executable(path);
    }
    builder.build().map_err(|err| err.to_string())
}

fn chrome_path() -> Option<String> {
    let mut candidates = vec![
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".to_string(),
        "/Applications/Chromium.app/Contents/MacOS/Chromium".to_string(),
        "/usr/bin/google-chrome".to_string(),
        "/usr/bin/chromium".to_string(),
        "/usr/bin/chromium-browser".to_string(),
        r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe".to_string(),
    ];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join(r"Google\Chrome\Application\chrome.exe")
                .to_string_lossy()
                .into_owned(),
        );
    }
    candidates
        .into_iter()
        .find(|path| std::path::Path::new(path).exists())
}
