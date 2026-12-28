use lumos_arcanum::vault::{
    create_vault_at, list_public, put_secret, save_vault_at, unlock_vault_at,
};
use serde_json::json;
use std::fs;

#[test]
fn vault_encrypts_values_and_lists_only_public_fields() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("vault");
    create_vault_at("correct horse", &file).unwrap();
    let (key, mut data) = unlock_vault_at("correct horse", &file).unwrap();
    put_secret(
        &mut data,
        "github-token",
        json!({ "kind": "secret", "value": "dummy-test-value" }),
    )
    .unwrap();
    save_vault_at(&file, &key, &data).unwrap();

    let listed = list_public(&data);
    assert_eq!(listed[0]["name"], "github-token");
    assert!(listed[0].get("value").is_none());

    let raw = fs::read_to_string(&file).unwrap();
    assert!(!raw.contains("dummy-test-value"));
    let payload: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(payload["version"], 1);
    assert_eq!(payload["kdf"], "scrypt");
    for field in ["salt", "iv", "tag", "ciphertext"] {
        assert!(payload.get(field).and_then(|v| v.as_str()).is_some());
    }

    let err = unlock_vault_at("wrong-password", &file).unwrap_err();
    assert!(err.to_string().contains("Wrong vault password"));
}
