use crate::error::{LumosError, Result};
use regex::Regex;
use std::sync::OnceLock;
use url::Url;

fn name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[\p{L}\p{N}._:-]{1,80}$").expect("name regex"))
}

pub fn assert_name(name: &str) -> Result<&str> {
    if name_re().is_match(name) {
        Ok(name)
    } else {
        Err(LumosError::msg(
            "Secret names may use letters, numbers, dot, underscore, colon, and hyphen.",
        ))
    }
}

pub fn normalize_site(site: &str) -> String {
    if site.is_empty() {
        return String::new();
    }
    let parsed = if site.contains("://") {
        Url::parse(site)
    } else {
        Url::parse(&format!("https://{site}"))
    };
    match parsed {
        Ok(url) => url.host_str().unwrap_or("").to_ascii_lowercase(),
        Err(_) => site
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase(),
    }
}

pub fn login_name(site: &str, label: Option<&str>) -> Result<String> {
    let host = normalize_site(site);
    if host.is_empty() {
        return Err(LumosError::msg("A site is required for a saved login."));
    }
    let name = match label {
        Some(label) if !label.is_empty() => format!("site:{host}:{label}"),
        _ => format!("site:{host}"),
    };
    assert_name(&name)?;
    Ok(name)
}
