#!/usr/bin/env node
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { registerAppResource, registerAppTool, RESOURCE_MIME_TYPE } from "@modelcontextprotocol/ext-apps/server";
import { z } from "zod";
import { loadCardHtml } from "./card.js";
import { writeEnvValue } from "./envfile.js";
import { startFallback } from "./fallback.js";
import { fillLogin } from "./login.js";
import { loginName, normalizeSite } from "./names.js";
import { Session } from "./session.js";

const CARD_URI = "ui://lumos-arcanum/card.html";
const session = new Session();
const fallback = await startFallback(session, handleApp);

const server = new McpServer({ name: "lumos-arcanum", version: "0.1.0" });

registerAppResource(server, "Lumos Arcanum card", CARD_URI, { mimeType: RESOURCE_MIME_TYPE }, async () => ({
  contents: [{ uri: CARD_URI, mimeType: RESOURCE_MIME_TYPE, text: loadCardHtml() }],
}));

function modelText(text, extra = {}) {
  return {
    content: [{ type: "text", text }],
    structuredContent: extra,
  };
}

function uiTool(name, description, schema, handler) {
  registerAppTool(
    server,
    name,
    {
      description,
      inputSchema: schema,
      _meta: { ui: { resourceUri: CARD_URI } },
    },
    handler,
  );
}

function appTool(name, description, schema, handler) {
  registerAppTool(
    server,
    name,
    {
      description,
      inputSchema: schema,
      _meta: { ui: { resourceUri: CARD_URI, visibility: ["app"] } },
    },
    async (args) => {
      try {
        const result = await handler(args || {});
        return { content: [{ type: "text", text: JSON.stringify(result) }] };
      } catch (err) {
        return { isError: true, content: [{ type: "text", text: JSON.stringify({ error: err.message }) }] };
      }
    },
  );
}

async function openAndWait(request, message) {
  const pending = session.openRequest(request);
  const wait = session.wait(pending.id);
  const result = await wait;
  return modelText(
    `${message} Status: ${result.status}. Name: ${result.name || "none"}. If no card appeared, open the local Lumos Arcanum page in this app. Do not ask the user to paste a secret into chat.`,
    { ...result, fallback: fallback.url },
  );
}

uiTool(
  "lumos_status",
  "Return whether the Lumos Arcanum vault exists and is unlocked. Never returns secret values.",
  {},
  async () => modelText(JSON.stringify(session.status()), session.status()),
);

uiTool(
  "lumos_list",
  "List saved secret names and whether each is a login. Never returns values, usernames, or passwords.",
  {},
  async () => {
    if (session.status().vault !== "unlocked") {
      await openAndWait({ mode: "unlock", reason: "Unlock the vault to list secret names." }, "Unlock card opened.");
    }
    if (session.status().vault !== "unlocked") {
      return modelText("Vault is still locked. Secret names were not listed.");
    }
    const items = session.list();
    return modelText(JSON.stringify(items), { items });
  },
);

uiTool(
  "lumos_request_secret",
  "Open the Lumos Arcanum card so the user can save a password, API key, or login. The model never receives the value.",
  {
    name: z.string().optional(),
    reason: z.string(),
    kind: z.enum(["secret", "login"]).optional(),
    site: z.string().optional(),
    label: z.string().optional(),
    envFile: z.string().optional(),
  },
  async ({ name, reason, kind, site, label, envFile }) => {
    const resolved = kind === "login" ? (name || loginName(site, label)) : name;
    return openAndWait(
      { mode: "save", name: resolved, reason, kind: kind || "secret", site, label, envFile },
      "Save card opened.",
    );
  },
);

uiTool(
  "lumos_reveal",
  "Open the Lumos Arcanum card so the user can reveal a saved secret. The value stays on the card.",
  { name: z.string(), reason: z.string().optional() },
  async ({ name, reason }) => openAndWait({ mode: "reveal", name, reason: reason || `Reveal ${name}` }, "Reveal card opened."),
);

uiTool(
  "lumos_replace",
  "Open the Lumos Arcanum card so the user can replace a saved secret.",
  { name: z.string(), reason: z.string().optional(), kind: z.enum(["secret", "login"]).optional() },
  async ({ name, reason, kind }) => openAndWait({ mode: "replace", name, reason: reason || `Replace ${name}`, kind: kind || "secret" }, "Replace card opened."),
);

uiTool(
  "lumos_delete",
  "Open the Lumos Arcanum card so the user can delete a saved secret.",
  { name: z.string(), reason: z.string().optional() },
  async ({ name, reason }) => openAndWait({ mode: "delete", name, reason: reason || `Delete ${name}` }, "Delete card opened."),
);

uiTool(
  "lumos_request_otp",
  "Open the Lumos Arcanum card for a one-time code. The code is not stored.",
  { reason: z.string(), name: z.string().optional() },
  async ({ reason, name }) => openAndWait({ mode: "otp", name: name || "otp", reason, kind: "otp" }, "Code card opened."),
);

uiTool(
  "lumos_unlock",
  "Open the Lumos Arcanum card so the user can unlock the vault. The vault password never enters the chat.",
  { reason: z.string().optional() },
  async ({ reason }) => openAndWait({ mode: "unlock", reason: reason || "Unlock the vault." }, "Unlock card opened."),
);

uiTool(
  "lumos_lock",
  "Lock the Lumos Arcanum vault for this helper session.",
  {},
  async () => modelText(JSON.stringify(session.lock()), session.status()),
);

uiTool(
  "lumos_login",
  "Log into a site with a saved Lumos Arcanum login. Returns only success or failure. Never returns the login, password, or a screenshot.",
  {
    url: z.string(),
    name: z.string().optional(),
    label: z.string().optional(),
  },
  async ({ url, name, label }) => {
    if (session.status().vault !== "unlocked") {
      await openAndWait({ mode: "unlock", reason: "Unlock the vault to log in." }, "Unlock card opened.");
    }
    const site = normalizeSite(url);
    let loginId = name;
    if (!loginId) {
      const matches = session.findLogins(site);
      if (label) loginId = loginName(site, label);
      else if (matches.length === 1) loginId = matches[0].name;
      else if (matches.length === 0) {
        await openAndWait(
          { mode: "save", kind: "login", site, label, name: loginName(site, label), reason: `Save a login for ${site}` },
          "Login card opened.",
        );
        loginId = loginName(site, label);
      } else {
        return modelText("Several saved accounts exist for this site. Ask the user which account label to use.", { status: "need_label", accounts: matches });
      }
    }
    const entry = session.getLogin(loginId);
    const result = await fillLogin({
      url,
      username: entry.username,
      password: entry.password,
      requestOtp: async () => {
        session.openRequest({ mode: "otp", name: "otp", reason: "Enter the one-time code for this login.", kind: "otp" });
        const pending = session.pending;
        await session.wait(pending.id);
        return session.takeOtp();
      },
    });
    return modelText(JSON.stringify({ status: result.status, ok: result.ok, detail: result.detail || null }), result);
  },
);

appTool("lumos_app_status", "Card status", {}, async () => session.status());
appTool("lumos_app_create_vault", "Create vault", { password: z.string() }, async ({ password }) => finishUnlock(session.create(password)));
appTool("lumos_app_unlock", "Unlock vault", { password: z.string() }, async ({ password }) => finishUnlock(session.unlock(password)));
appTool(
  "lumos_app_save",
  "Save from card",
  {
    id: z.string(),
    name: z.string().optional(),
    kind: z.string().optional(),
    value: z.string().optional(),
    username: z.string().optional(),
    password: z.string().optional(),
    site: z.string().optional(),
    label: z.string().optional(),
    envFile: z.string().optional(),
  },
  async (payload) => {
    const result = session.saveFromCard(payload.id, payload);
    if (payload.envFile) {
      const entry = session.data.secrets[result.name];
      const value = entry.kind === "login" ? entry.password : entry.value;
      writeEnvValue(payload.envFile, payload.name || result.name, value);
      session.pending.wroteEnv = true;
      result.wroteEnv = true;
    }
    return { status: result.status, name: result.name };
  },
);
appTool("lumos_app_reveal", "Reveal on card", { id: z.string() }, async ({ id }) => session.revealFromCard(id));
appTool("lumos_app_delete", "Delete from card", { id: z.string() }, async ({ id }) => session.deleteFromCard(id));
appTool("lumos_app_submit_otp", "Submit code", { id: z.string(), code: z.string() }, async ({ id, code }) => session.submitOtp(id, code));
appTool("lumos_app_cancel", "Close card", { id: z.string() }, async ({ id }) => session.cancel(id));

function finishUnlock(status) {
  if (session.pending && session.pending.status === "pending" && session.pending.mode === "unlock") {
    session.finish(session.pending.id, "unlocked");
  }
  return status;
}

async function handleApp(name, body) {
  const tools = {
    lumos_app_status: () => session.status(),
    lumos_app_create_vault: () => finishUnlock(session.create(body.password)),
    lumos_app_unlock: () => finishUnlock(session.unlock(body.password)),
    lumos_app_save: () => {
      const result = session.saveFromCard(body.id, body);
      if (body.envFile) {
        const entry = session.data.secrets[result.name];
        const value = entry.kind === "login" ? entry.password : entry.value;
        writeEnvValue(body.envFile, body.name || result.name, value);
      }
      return { status: result.status, name: result.name };
    },
    lumos_app_reveal: () => session.revealFromCard(body.id),
    lumos_app_delete: () => session.deleteFromCard(body.id),
    lumos_app_submit_otp: () => session.submitOtp(body.id, body.code),
    lumos_app_cancel: () => session.cancel(body.id),
  };
  if (!tools[name]) throw new Error("Unknown card action.");
  return tools[name]();
}

const transport = new StdioServerTransport();
await server.connect(transport);
