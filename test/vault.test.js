import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createVault, listPublic, putSecret, unlockVault } from "../src/vault.js";

test("vault encrypts values and lists only public fields", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "lumos-"));
  const file = path.join(dir, "vault");
  createVault("correct horse", file);
  const opened = unlockVault("correct horse", file);
  putSecret(opened.data, "github-token", { kind: "secret", value: "super-secret-value" });
  const listed = listPublic(opened.data);
  assert.equal(listed[0].name, "github-token");
  assert.equal(listed[0].value, undefined);
  const raw = fs.readFileSync(file, "utf8");
  assert.equal(raw.includes("super-secret-value"), false);
  assert.throws(() => unlockVault("wrong-password", file), /Wrong vault password/);
});
