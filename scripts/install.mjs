#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const home = os.homedir();
const node = process.execPath;
const server = path.join(root, "src", "server.js");
const skill = fs.readFileSync(path.join(root, "SKILL.md"), "utf8");

const skillTargets = [
  path.join(home, ".grok/agent-host-daemon/cursor_agent_stores/u376159710/files/skills/lumos-arcanum/SKILL.md"),
  path.join(home, ".agents/skills/lumos-arcanum/SKILL.md"),
];

for (const target of skillTargets) {
  fs.mkdirSync(path.dirname(target), { recursive: true });
  fs.writeFileSync(target, skill);
}

upsertJsonMcp(path.join(home, ".cursor/mcp.json"));
upsertClaudeDesktop(path.join(home, "Library/Application Support/Claude/claude_desktop_config.json"));
upsertTomlServer(path.join(home, ".grok/config.toml"), "mcp_servers.lumos-arcanum");
upsertTomlServer(path.join(home, ".codex/config.toml"), "mcp_servers.lumos-arcanum");
registerClaudeCode();

console.log("Lumos Arcanum installed. Reload the chat app so the MCP server and skill load.");

function registerClaudeCode() {
  const listed = spawnSync("claude", ["mcp", "get", "lumos-arcanum"], { encoding: "utf8" });
  if (listed.status === 0) return;
  spawnSync("claude", ["mcp", "add", "--scope", "user", "lumos-arcanum", "--", node, server], {
    encoding: "utf8",
  });
}

function serverEntry() {
  return { command: node, args: [server] };
}

function upsertJsonMcp(file) {
  const current = readJson(file, { mcpServers: {} });
  current.mcpServers = current.mcpServers || {};
  current.mcpServers["lumos-arcanum"] = serverEntry();
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(current, null, 2) + "\n");
}

function upsertClaudeDesktop(file) {
  if (!fs.existsSync(file) && process.platform !== "darwin") return;
  const current = readJson(file, {});
  current.mcpServers = current.mcpServers || {};
  current.mcpServers["lumos-arcanum"] = serverEntry();
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(current, null, 2) + "\n");
}

function upsertTomlServer(file, table) {
  const block = [
    `[${table}]`,
    `command = ${JSON.stringify(node)}`,
    `args = [${JSON.stringify(server)}]`,
    "startup_timeout_sec = 30",
    "tool_timeout_sec = 700",
    "",
  ].join("\n");
  let text = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
  const re = new RegExp(`\\[${table.replace(".", "\\.")}\\][\\s\\S]*?(?=\\n\\[|$)`);
  text = re.test(text) ? text.replace(re, block.trim() + "\n") : `${text.trimEnd()}\n\n${block}`;
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text.endsWith("\n") ? text : `${text}\n`);
}

function readJson(file, fallback) {
  if (!fs.existsSync(file)) return fallback;
  return JSON.parse(fs.readFileSync(file, "utf8"));
}
