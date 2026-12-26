import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

export function loadCardHtml() {
  const html = fs.readFileSync(path.join(root, "ui", "card.html"), "utf8");
  let sdk = fs.readFileSync(
    path.join(root, "node_modules", "@modelcontextprotocol", "ext-apps", "dist", "src", "app-with-deps.js"),
    "utf8",
  );
  sdk = sdk.replace(/export\{[\s\S]*?\};\s*$/, "window.LumosMcp={App:eI};");
  return html.replace("/*SDK*/", () => sdk);
}
