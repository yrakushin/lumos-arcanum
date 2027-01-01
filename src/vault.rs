use crate::error::{LumosError, Result};
use crate::names::assert_name;
use crate::paths::{app_dir, vault_path};
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::Utc;
use rand::RngCore;
use scrypt::{scrypt, Params};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

const KEY_LEN: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultFile {
    pub version: u32,
    pub kdf: String,
    pub salt: String,
    pub iv: String,
    pub tag: String,
    pub ciphertext: String,
}

pub fn vault_exists() -> bool {
    vault_path().exists()
}

pub fn vault_exists_at(file: &Path) -> bool {
    file.exists()
}

pub fn create_vault(password: &str) -> Result<Value> {
    create_vault_at(password, &vault_path())
}

pub fn create_vault_at(password: &str, file: &Path) -> Result<Value> {
    create_unlocked_at(password, file).map(|(_, data)| data)
}

pub(crate) fn create_unlocked_at(password: &str, file: &Path) -> Result<(Vec<u8>, Value)> {
    if password.len() < 8 {
        return Err(LumosError::msg(
            "Vault password must be at least 8 characters.",
        ));
    }
    if vault_exists_at(file) {
        return Err(LumosError::msg("Vault already exists."));
    }
    let data = json!({ "secrets": {} });
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let key = derive_key(password, &salt)?;
    write_encrypted_with_key(file, &key, &data, Some(salt.to_vec()))?;
    Ok((key, data))
}

pub fn unlock_vault(password: &str) -> Result<(Vec<u8>, Value)> {
    unlock_vault_at(password, &vault_path())
}

pub fn unlock_vault_at(password: &str, file: &Path) -> Result<(Vec<u8>, Value)> {
    if !vault_exists_at(file) {
        return Err(LumosError::msg("Vault does not exist."));
    }
    let raw: VaultFile = serde_json::from_str(&fs::read_to_string(file)?)?;
    let salt = decode(&raw.salt)?;
    let key = derive_key(password, &salt)?;
    let data = decrypt(&key, &raw)?;
    Ok((key, data))
}

pub fn save_vault(key: &[u8], data: &Value) -> Result<()> {
    save_vault_at(&vault_path(), key, data)
}

pub fn save_vault_at(file: &Path, key: &[u8], data: &Value) -> Result<()> {
    write_encrypted_with_key(file, key, data, None)
}

pub fn list_public(data: &Value) -> Vec<Value> {
    data.get("secrets")
        .and_then(Value::as_object)
        .map(|secrets| {
            secrets
                .iter()
                .map(|(name, entry)| public_entry(name, entry))
                .collect()
        })
        .unwrap_or_default()
}

pub fn public_entry(name: &str, entry: &Value) -> Value {
    json!({
        "name": name,
        "kind": entry.get("kind").cloned().unwrap_or(Value::Null),
        "label": entry.get("label").cloned().unwrap_or(Value::Null),
        "site": entry.get("site").cloned().unwrap_or(Value::Null),
        "hasUsername": entry.get("username").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false),
        "updatedAt": entry.get("updatedAt").cloned().unwrap_or(Value::Null),
    })
}

pub fn put_secret(data: &mut Value, name: &str, mut entry: Value) -> Result<Value> {
    assert_name(name)?;
    if let Some(obj) = entry.as_object_mut() {
        obj.insert(
            "updatedAt".into(),
            json!(Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        );
    }
    let secrets = data
        .as_object_mut()
        .and_then(|root| {
            if !root.contains_key("secrets") {
                root.insert("secrets".into(), json!({}));
            }
            root.get_mut("secrets")
        })
        .and_then(Value::as_object_mut)
        .ok_or_else(|| LumosError::msg("Vault data is invalid."))?;
    secrets.insert(name.to_string(), entry.clone());
    Ok(public_entry(name, &entry))
}

pub fn delete_secret(data: &mut Value, name: &str) -> Result<()> {
    assert_name(name)?;
    let secrets = data
        .get_mut("secrets")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| LumosError::msg("Vault data is invalid."))?;
    if secrets.remove(name).is_none() {
        return Err(LumosError::msg("Secret not found."));
    }
    Ok(())
}

fn write_encrypted_with_key(
    file: &Path,
    key: &[u8],
    data: &Value,
    salt: Option<Vec<u8>>,
) -> Result<()> {
    ensure_dir(file.parent().unwrap_or(&app_dir()))?;
    let existing_salt = if let Some(salt) = salt {
        salt
    } else if file.exists() {
        let raw: VaultFile = serde_json::from_str(&fs::read_to_string(file)?)?;
        decode(&raw.salt)?
    } else {
        let mut salt = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut salt);
        salt.to_vec()
    };
    let mut iv = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut iv);
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|_| LumosError::msg("Could not encrypt vault."))?;
    let nonce = Nonce::from_slice(&iv);
    let packed = cipher
        .encrypt(nonce, serde_json::to_vec(data)?.as_ref())
        .map_err(|_| LumosError::msg("Could not encrypt vault."))?;
    if packed.len() < 16 {
        return Err(LumosError::msg("Could not encrypt vault."));
    }
    let (ciphertext, tag) = packed.split_at(packed.len() - 16);
    let payload = VaultFile {
        version: 1,
        kdf: "scrypt".into(),
        salt: STANDARD.encode(existing_salt),
        iv: STANDARD.encode(iv),
        tag: STANDARD.encode(tag),
        ciphertext: STANDARD.encode(ciphertext),
    };
    let tmp = tmp_path(file);
    fs::write(&tmp, serde_json::to_string(&payload)?)?;
    set_mode(&tmp, 0o600)?;
    fs::rename(&tmp, file)?;
    set_mode(file, 0o600)?;
    set_mode(file.parent().unwrap_or(&app_dir()), 0o700)?;
    Ok(())
}

fn decrypt(key: &[u8], raw: &VaultFile) -> Result<Value> {
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|_| LumosError::msg("Wrong vault password."))?;
    let iv = decode(&raw.iv)?;
    let mut packed = decode(&raw.ciphertext)?;
    packed.extend(decode(&raw.tag)?);
    let nonce = Nonce::from_slice(&iv);
    let plain = cipher
        .decrypt(nonce, packed.as_ref())
        .map_err(|_| LumosError::msg("Wrong vault password."))?;
    Ok(serde_json::from_slice(&plain)?)
}

fn derive_key(password: &str, salt: &[u8]) -> Result<Vec<u8>> {
    let params = Params::new(14, 8, 1, KEY_LEN)
        .map_err(|_| LumosError::msg("Could not derive vault key."))?;
    let mut key = vec![0u8; KEY_LEN];
    scrypt(password.as_bytes(), salt, &params, &mut key)
        .map_err(|_| LumosError::msg("Could not derive vault key."))?;
    Ok(key)
}

fn decode(value: &str) -> Result<Vec<u8>> {
    STANDARD
        .decode(value)
        .map_err(|_| LumosError::msg("Vault file is invalid."))
}

fn ensure_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    set_mode(dir, 0o700)?;
    Ok(())
}

fn tmp_path(file: &Path) -> PathBuf {
    PathBuf::from(format!("{}.{}.tmp", file.display(), std::process::id()))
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

#[allow(dead_code)]
fn empty_secrets() -> Map<String, Value> {
    Map::new()
}
