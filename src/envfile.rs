use crate::error::{LumosError, Result};
use regex::Regex;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

fn key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").expect("env key regex"))
}

pub fn write_env_value(file_path: &str, key: &str, value: &str) -> Result<()> {
    if file_path.is_empty() {
        return Err(LumosError::msg("An env file path is required."));
    }
    if !key_re().is_match(key) {
        return Err(LumosError::msg("Invalid env key."));
    }
    let resolved = Path::new(file_path);
    let resolved = if resolved.is_absolute() {
        resolved.to_path_buf()
    } else {
        std::env::current_dir()?.join(resolved)
    };
    let mut body = String::new();
    if resolved.exists() {
        body = fs::read_to_string(&resolved)?;
    }
    let line = format!("{key}={}", escape_env(value));
    let re =
        Regex::new(&format!(r"(?m)^{key}=.*$")).map_err(|err| LumosError::msg(err.to_string()))?;
    let next = if re.is_match(&body) {
        re.replace(&body, line.as_str()).into_owned()
    } else {
        let mut next = body;
        if !next.is_empty() && !next.ends_with('\n') {
            next.push('\n');
        }
        next.push_str(&line);
        next.push('\n');
        next
    };
    if let Some(parent) = resolved.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&resolved, next)?;
    set_mode(&resolved, 0o600)?;
    Ok(())
}

fn escape_env(value: &str) -> String {
    let safe = Regex::new(r"^[A-Za-z0-9_./:+-]+$").expect("safe env");
    if safe.is_match(value) {
        value.to_string()
    } else {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn set_mode(path: &Path, mode: u32) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    }
    let _ = (path, mode);
    Ok(())
}
