import fs from "node:fs";
import path from "node:path";

export function writeEnvValue(filePath, key, value) {
  if (!filePath || typeof filePath !== "string") {
    throw new Error("An env file path is required.");
  }
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(key)) {
    throw new Error("Invalid env key.");
  }
  const resolved = path.resolve(filePath);
  let body = "";
  if (fs.existsSync(resolved)) body = fs.readFileSync(resolved, "utf8");
  const line = `${key}=${escapeEnv(value)}`;
  const re = new RegExp(`^${key}=.*$`, "m");
  const next = re.test(body) ? body.replace(re, line) : `${body}${body && !body.endsWith("\n") ? "\n" : ""}${line}\n`;
  fs.mkdirSync(path.dirname(resolved), { recursive: true });
  fs.writeFileSync(resolved, next, { mode: 0o600 });
  fs.chmodSync(resolved, 0o600);
  return { path: resolved, key };
}

function escapeEnv(value) {
  if (/^[A-Za-z0-9_./:+-]+$/.test(value)) return value;
  return `"${String(value).replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`;
}
