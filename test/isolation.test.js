import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

test("card save keeps the secret out of model-visible status", async () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "lumos-home-"));
  process.env.LUMOS_HOME = home;
  const { Session } = await import("../src/session.js");
  const session = new Session();
  session.create("correct horse");
  const pending = session.openRequest({
    mode: "save",
    name: "api-key",
    reason: "Need a key",
    kind: "secret",
  });
  const wait = session.wait(pending.id, 2000);
  session.saveFromCard(pending.id, { name: "api-key", kind: "secret", value: "leak-me-not" });
  const result = await wait;
  const visible = JSON.stringify({ result, status: session.status(), list: session.list() });
  assert.equal(visible.includes("leak-me-not"), false);
  assert.equal(result.status, "saved");
  assert.equal(session.status().pending.status, "saved");
  const vault = fs.readFileSync(path.join(home, "vault"), "utf8");
  assert.equal(vault.includes("leak-me-not"), false);
});
