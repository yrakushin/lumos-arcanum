use std::env;
use std::path::PathBuf;

pub fn app_dir() -> PathBuf {
    if let Ok(home) = env::var("LUMOS_HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    dirs_home().join(".lumos-arcanum")
}

pub fn vault_path() -> PathBuf {
    app_dir().join("vault")
}

pub fn dirs_home() -> PathBuf {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}
