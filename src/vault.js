import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { APP_DIR, VAULT_PATH } from "./paths.js";
import { assertName } from "./names.js";

const SCRYPT = { N: 16384, r: 8, p: 1, maxmem: 64 * 1024 * 1024 };

function ensureDir(dir = APP_DIR) {
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
}

export function vaultExists(file = VAULT_PATH) {
  return fs.existsSync(file);
}

export function createVault(password, file = VAULT_PATH) {
  if (typeof password !== "string" || password.length < 8) {
    throw new Error("Vault password must be at least 8 characters.");
  }
  if (vaultExists(file)) throw new Error("Vault already exists.");
  const data = { secrets: {} };
  writeEncrypted(file, password, data);
  return data;
}

export function unlockVault(password, file = VAULT_PATH) {
  if (!vaultExists(file)) throw new Error("Vault does not exist.");
  const raw = JSON.parse(fs.readFileSync(file, "utf8"));
  const key = crypto.scryptSync(password, Buffer.from(raw.salt, "base64"), 32, SCRYPT);
  const decipher = crypto.createDecipheriv("aes-256-gcm", key, Buffer.from(raw.iv, "base64"));
  decipher.setAuthTag(Buffer.from(raw.tag, "base64"));
  try {
    const plain = Buffer.concat([
      decipher.update(Buffer.from(raw.ciphertext, "base64")),
      decipher.final(),
    ]);
    return { key, data: JSON.parse(plain.toString("utf8")) };
  } catch {
    throw new Error("Wrong vault password.");
  }
}

export function saveVault(file, key, data) {
  writeEncryptedWithKey(file, key, data);
}

export function publicEntry(name, entry) {
  return {
    name,
    kind: entry.kind,
    label: entry.label || null,
    site: entry.site || null,
    hasUsername: Boolean(entry.username),
    updatedAt: entry.updatedAt,
  };
}

export function listPublic(data) {
  return Object.entries(data.secrets || {}).map(([name, entry]) => publicEntry(name, entry));
}

export function putSecret(data, name, entry) {
  assertName(name);
  data.secrets[name] = {
    ...entry,
    updatedAt: new Date().toISOString(),
  };
  return publicEntry(name, data.secrets[name]);
}

export function deleteSecret(data, name) {
  assertName(name);
  if (!data.secrets[name]) throw new Error("Secret not found.");
  delete data.secrets[name];
}

function writeEncrypted(file, password, data) {
  const salt = crypto.randomBytes(16);
  const key = crypto.scryptSync(password, salt, 32, SCRYPT);
  writeEncryptedWithKey(file, key, data, salt);
}

function writeEncryptedWithKey(file, key, data, salt) {
  ensureDir(path.dirname(file));
  let existingSalt = salt;
  if (!existingSalt && fs.existsSync(file)) {
    existingSalt = Buffer.from(JSON.parse(fs.readFileSync(file, "utf8")).salt, "base64");
  }
  if (!existingSalt) existingSalt = crypto.randomBytes(16);
  const iv = crypto.randomBytes(12);
  const cipher = crypto.createCipheriv("aes-256-gcm", key, iv);
  const ciphertext = Buffer.concat([
    cipher.update(Buffer.from(JSON.stringify(data), "utf8")),
    cipher.final(),
  ]);
  const payload = {
    version: 1,
    kdf: "scrypt",
    salt: existingSalt.toString("base64"),
    iv: iv.toString("base64"),
    tag: cipher.getAuthTag().toString("base64"),
    ciphertext: ciphertext.toString("base64"),
  };
  const tmp = `${file}.${process.pid}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(payload), { mode: 0o600 });
  fs.renameSync(tmp, file);
  fs.chmodSync(file, 0o600);
  fs.chmodSync(path.dirname(file), 0o700);
}
