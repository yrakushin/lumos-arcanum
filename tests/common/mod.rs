use std::sync::{Mutex, MutexGuard};

#[allow(dead_code)]
static HOME_LOCK: Mutex<()> = Mutex::new(());

#[allow(dead_code)]
pub struct IsolatedHome {
    _guard: MutexGuard<'static, ()>,
    dir: tempfile::TempDir,
}

#[allow(dead_code)]
impl IsolatedHome {
    pub fn new() -> Self {
        let guard = HOME_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let dir = tempfile::tempdir().expect("temp LUMOS_HOME");
        std::env::set_var("LUMOS_HOME", dir.path());
        Self { _guard: guard, dir }
    }

    pub fn path(&self) -> &std::path::Path {
        self.dir.path()
    }
}

pub fn card_token_from(html: &str) -> String {
    let marker = "const CARD_TOKEN = ";
    let start = html.find(marker).expect("card token missing from HTML") + marker.len();
    let rest = &html[start..];
    let end = rest.find(';').expect("card token terminator missing");
    serde_json::from_str(rest[..end].trim()).expect("card token JSON")
}
