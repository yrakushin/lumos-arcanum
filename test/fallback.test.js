import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

test("fallback page requires the open token and keeps secrets off status", async () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "lumos-fb-"));
  process.env.LUMOS_HOME = home;
  const { Session } = await import("../src/session.js");
  const { startFallback } = await import("../src/fallback.js");
  const session = new Session();
  const fallback = await startFallback(session, async (name, body) => {
    if (name === "lumos_app_status") return session.status();
    if (name === "lumos_app_create_vault") return session.create(body.password);
    if (name === "lumos_app_save") return session.saveFromCard(body.id, body);
    throw new Error("unknown");
  });

  const denied = await fetch(fallback.url.replace(/t=.*/, "t=nope"));
  assert.equal(denied.status, 403);

  const page = await fetch(fallback.url);
  assert.equal(page.status, 200);
  const cookie = page.headers.get("set-cookie");
  assert.match(cookie, /lumos=/);
  const html = await page.text();
  assert.match(html, /Lumos Arcanum/);
  assert.equal(html.includes("leak-me-not"), false);

  const blocked = await fetch(`http://127.0.0.1:${fallback.port}/api/lumos_app_status`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: "{}",
  });
  assert.equal(blocked.status, 403);

  const headers = { "content-type": "application/json", cookie: cookie.split(";")[0] };
  await fetch(`http://127.0.0.1:${fallback.port}/api/lumos_app_create_vault`, {
    method: "POST",
    headers,
    body: JSON.stringify({ password: "correct horse" }),
  });
  const pending = session.openRequest({ mode: "save", name: "token", kind: "secret", reason: "save" });
  await fetch(`http://127.0.0.1:${fallback.port}/api/lumos_app_save`, {
    method: "POST",
    headers,
    body: JSON.stringify({ id: pending.id, name: "token", kind: "secret", value: "leak-me-not" }),
  });
  const status = await fetch(`http://127.0.0.1:${fallback.port}/api/lumos_app_status`, {
    method: "POST",
    headers,
    body: "{}",
  }).then((res) => res.text());
  assert.equal(status.includes("leak-me-not"), false);
  fallback.close();
});
