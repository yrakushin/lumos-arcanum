use crate::error::{LumosError, Result};
use crate::paths::dirs_home;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SKILL: &str = include_str!("../SKILL.md");
const INSTALL_GUIDE: &str = include_str!("../INSTALL.md");

pub fn install() -> Result<()> {
    let home = dirs_home();
    let binary = install_binary()?;
    write_skill(&home.join(".agents/skills/lumos-arcanum/SKILL.md"))?;
    write_skill(&home.join(".cursor/skills/lumos-arcanum/SKILL.md"))?;
    upsert_json_mcp(&home.join(".cursor/mcp.json"), &binary)?;
    upsert_claude_desktop(&claude_desktop_config(&home), &binary)?;
    upsert_toml_server(
        &home.join(".grok/config.toml"),
        "mcp_servers.lumos-arcanum",
        &binary,
    )?;
    upsert_toml_server(&codex_config(&home), "mcp_servers.lumos-arcanum", &binary)?;
    register_claude_code(&binary);
    println!("Lumos Arcanum installed. Reload the chat app so the MCP server and skill load.");
    Ok(())
}

fn install_binary() -> Result<PathBuf> {
    let current = std::env::current_exe()?;
    let dest_dir = crate::paths::app_dir().join("bin");
    fs::create_dir_all(&dest_dir)?;
    let dest = dest_dir.join(if cfg!(windows) {
        "lumos-arcanum.exe"
    } else {
        "lumos-arcanum"
    });
    let tmp = dest_dir.join(format!(".lumos-arcanum.{}.tmp", std::process::id()));
    let installed = (|| {
        fs::copy(&current, &tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
        }
        sign_macos(&tmp)?;
        fs::rename(&tmp, &dest)?;
        Ok(dest.clone())
    })();
    if installed.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    installed
}

fn sign_macos(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("codesign")
            .args(["--force", "--sign", "-", "--identifier", "lumos-arcanum"])
            .arg(path)
            .status()?;
        if !status.success() {
            return Err(LumosError::msg("Could not sign the Lumos Arcanum helper."));
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
    }
    Ok(())
}

fn write_skill(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, SKILL)?;
    fs::write(path.with_file_name("INSTALL.md"), INSTALL_GUIDE)?;
    Ok(())
}

fn upsert_json_mcp(file: &Path, binary: &Path) -> Result<()> {
    let mut current = read_json(file, json!({ "mcpServers": {} }))?;
    if !current
        .get("mcpServers")
        .map(Value::is_object)
        .unwrap_or(false)
    {
        current["mcpServers"] = json!({});
    }
    current["mcpServers"]["lumos-arcanum"] = json!({
        "command": binary.to_string_lossy(),
        "args": []
    });
    write_json(file, &current)
}

fn claude_desktop_config(home: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("Claude/claude_desktop_config.json");
        }
    }
    #[cfg(target_os = "macos")]
    {
        return home.join("Library/Application Support/Claude/claude_desktop_config.json");
    }
    #[cfg(not(target_os = "macos"))]
    {
        home.join(".config/Claude/claude_desktop_config.json")
    }
}

fn codex_config(home: &Path) -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"))
        .join("config.toml")
}

fn upsert_claude_desktop(file: &Path, binary: &Path) -> Result<()> {
    if !file.exists() && !cfg!(target_os = "macos") {
        let parent_exists = file.parent().map(Path::exists).unwrap_or(false);
        if !parent_exists {
            return Ok(());
        }
    }
    let mut current = read_json(file, json!({}))?;
    if !current
        .get("mcpServers")
        .map(Value::is_object)
        .unwrap_or(false)
    {
        current["mcpServers"] = json!({});
    }
    current["mcpServers"]["lumos-arcanum"] = json!({
        "command": binary.to_string_lossy(),
        "args": []
    });
    write_json(file, &current)
}

fn upsert_toml_server(file: &Path, table: &str, binary: &Path) -> Result<()> {
    let block = format!(
        "[{table}]\ncommand = {}\nargs = []\nstartup_timeout_sec = 30\ntool_timeout_sec = 700\n",
        serde_json::to_string(&binary.to_string_lossy())?
    );
    let mut text = if file.exists() {
        fs::read_to_string(file)?
    } else {
        String::new()
    };
    let header = format!("[{table}]");
    if let Some(start) = text.find(&header) {
        let rest = &text[start + header.len()..];
        let end = rest
            .find("\n[")
            .map(|idx| start + header.len() + idx)
            .unwrap_or(text.len());
        text.replace_range(start..end, block.trim_end());
        if !text.ends_with('\n') {
            text.push('\n');
        }
    } else {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&block);
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(file, text)?;
    Ok(())
}

fn register_claude_code(binary: &Path) {
    let listed = Command::new("claude")
        .args(["mcp", "get", "lumos-arcanum"])
        .output();
    if matches!(listed, Ok(output) if output.status.success()) {
        let _ = Command::new("claude")
            .args(["mcp", "remove", "--scope", "user", "lumos-arcanum"])
            .output();
    }
    let _ = Command::new("claude")
        .args([
            "mcp",
            "add",
            "--scope",
            "user",
            "lumos-arcanum",
            "--",
            &binary.to_string_lossy(),
        ])
        .output();
}

fn read_json(file: &Path, fallback: Value) -> Result<Value> {
    if !file.exists() {
        return Ok(fallback);
    }
    Ok(serde_json::from_str(&fs::read_to_string(file)?)?)
}

fn write_json(file: &Path, value: &Value) -> Result<()> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(file, serde_json::to_string_pretty(value)? + "\n")?;
    Ok(())
}

#[allow(dead_code)]
fn install_error(message: &str) -> LumosError {
    LumosError::msg(message)
}
