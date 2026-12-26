import crypto from "node:crypto";
import { VAULT_PATH } from "./paths.js";
import {
  createVault,
  deleteSecret,
  listPublic,
  putSecret,
  saveVault,
  unlockVault,
  vaultExists,
} from "./vault.js";

const REQUEST_TTL_MS = 10 * 60 * 1000;

export class Session {
  constructor() {
    this.key = null;
    this.data = null;
    this.pending = null;
    this.waiters = new Map();
    this.otp = null;
  }

  status() {
    return {
      vault: vaultExists() ? (this.key ? "unlocked" : "locked") : "missing",
      pending: this.pending ? publicRequest(this.pending) : null,
    };
  }

  list() {
    this.assertUnlocked();
    return listPublic(this.data);
  }

  has(name) {
    if (!this.key) return { name, present: false, vault: this.status().vault };
    const entry = this.data.secrets[name];
    return { name, present: Boolean(entry), kind: entry?.kind || null };
  }

  create(password) {
    this.data = createVault(password);
    const opened = unlockVault(password);
    this.key = opened.key;
    this.data = opened.data;
    return this.status();
  }

  unlock(password) {
    const opened = unlockVault(password);
    this.key = opened.key;
    this.data = opened.data;
    return this.status();
  }

  lock() {
    this.key = null;
    this.data = null;
    this.otp = null;
    return this.status();
  }

  assertUnlocked() {
    if (!this.key || !this.data) throw new Error("Vault is locked.");
  }

  openRequest(request) {
    if (this.pending && this.pending.status === "pending") {
      throw new Error("Another Lumos Arcanum card is already open.");
    }
    this.pending = {
      id: cryptoId(),
      status: "pending",
      createdAt: Date.now(),
      ...request,
    };
    return this.pending;
  }

  wait(id, timeoutMs = REQUEST_TTL_MS) {
    return new Promise((resolve) => {
      const current = this.pending && this.pending.id === id ? this.pending : null;
      if (current && current.status !== "pending") {
        resolve(publicResult(current));
        return;
      }
      const timer = setTimeout(() => {
        this.waiters.delete(id);
        if (this.pending && this.pending.id === id && this.pending.status === "pending") {
          this.pending.status = "timeout";
        }
        resolve({ status: "timeout", name: current?.name || null });
      }, timeoutMs);
      this.waiters.set(id, (result) => {
        clearTimeout(timer);
        resolve(result);
      });
    });
  }

  finish(id, status, extra = {}) {
    if (!this.pending || this.pending.id !== id) throw new Error("No matching card request.");
    this.pending.status = status;
    Object.assign(this.pending, extra);
    const result = publicResult(this.pending);
    const waiter = this.waiters.get(id);
    if (waiter) {
      this.waiters.delete(id);
      waiter(result);
    }
    return result;
  }

  saveFromCard(id, payload) {
    this.assertUnlocked();
    const req = this.requirePending(id);
    const name = payload.name || req.name;
    if (!name) throw new Error("A secret name is required.");
    if (req.mode === "replace" && !this.data.secrets[name]) throw new Error("Secret not found.");
    const kind = payload.kind || req.kind || "secret";
    const entry = kind === "login"
      ? {
          kind: "login",
          username: payload.username || "",
          password: payload.password || "",
          site: payload.site || req.site || null,
          label: payload.label || req.label || null,
        }
      : { kind: "secret", value: payload.value || "" };
    if (kind === "login" && (!entry.username || !entry.password)) {
      throw new Error("Login and password are required.");
    }
    if (kind !== "login" && !entry.value) throw new Error("A value is required.");
    const saved = putSecret(this.data, name, entry);
    saveVault(VAULT_PATH, this.key, this.data);
    return this.finish(id, "saved", { name, saved });
  }

  revealFromCard(id) {
    this.assertUnlocked();
    const req = this.requirePending(id);
    const entry = this.data.secrets[req.name];
    if (!entry) throw new Error("Secret not found.");
    if (entry.kind === "login") {
      return { name: req.name, kind: "login", username: entry.username, password: entry.password };
    }
    return { name: req.name, kind: "secret", value: entry.value };
  }

  deleteFromCard(id) {
    this.assertUnlocked();
    const req = this.requirePending(id);
    deleteSecret(this.data, req.name);
    saveVault(VAULT_PATH, this.key, this.data);
    return this.finish(id, "deleted", { name: req.name });
  }

  submitOtp(id, code) {
    const req = this.requirePending(id);
    if (req.mode !== "otp") throw new Error("This card is not waiting for a code.");
    if (!code) throw new Error("A code is required.");
    this.otp = { requestId: id, code, used: false };
    return this.finish(id, "otp", { name: req.name || "otp" });
  }

  takeOtp() {
    if (!this.otp || this.otp.used) return null;
    this.otp.used = true;
    const code = this.otp.code;
    this.otp = null;
    return code;
  }

  cancel(id) {
    if (this.pending && this.pending.id === id && this.pending.mode === "reveal") {
      return this.finish(id, "shown");
    }
    return this.finish(id, "cancelled");
  }

  requirePending(id) {
    if (!this.pending || this.pending.id !== id || this.pending.status !== "pending") {
      throw new Error("No matching card request.");
    }
    return this.pending;
  }

  getLogin(name) {
    this.assertUnlocked();
    const entry = this.data.secrets[name];
    if (!entry || entry.kind !== "login") throw new Error("Saved login not found.");
    return entry;
  }

  findLogins(site) {
    this.assertUnlocked();
    return Object.entries(this.data.secrets)
      .filter(([, entry]) => entry.kind === "login" && (!site || entry.site === site))
      .map(([name, entry]) => ({ name, label: entry.label || null, site: entry.site || null }));
  }
}

function publicRequest(req) {
  return {
    id: req.id,
    mode: req.mode,
    name: req.name || null,
    reason: req.reason || null,
    kind: req.kind || "secret",
    site: req.site || null,
    label: req.label || null,
    envFile: req.envFile || null,
    status: req.status,
  };
}

function publicResult(req) {
  return {
    status: req.status,
    name: req.name || null,
    kind: req.kind || null,
    envFile: req.envFile || null,
    wroteEnv: Boolean(req.wroteEnv),
  };
}

function cryptoId() {
  return crypto.randomBytes(16).toString("hex");
}
