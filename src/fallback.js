import crypto from "node:crypto";
import http from "node:http";
import { loadCardHtml } from "./card.js";

export async function startFallback(_session, handlers) {
  const openToken = crypto.randomBytes(16).toString("hex");
  const cardCookie = crypto.randomBytes(16).toString("hex");
  const html = loadCardHtml();

  const server = http.createServer(async (req, res) => {
    try {
      const url = new URL(req.url, "http://127.0.0.1");
      if (req.method === "GET" && url.pathname === "/card") {
        if (url.searchParams.get("t") !== openToken) {
          res.writeHead(403).end("Forbidden");
          return;
        }
        res.writeHead(200, {
          "content-type": "text/html; charset=utf-8",
          "set-cookie": `lumos=${cardCookie}; HttpOnly; SameSite=Strict; Path=/`,
          "cache-control": "no-store",
        });
        res.end(html);
        return;
      }
      if (req.method === "POST" && url.pathname.startsWith("/api/")) {
        if (!cookieOk(req, cardCookie)) {
          json(res, 403, { error: "Forbidden" });
          return;
        }
        const name = url.pathname.slice("/api/".length);
        const body = await readJson(req);
        const result = await handlers(name, body);
        json(res, 200, result);
        return;
      }
      res.writeHead(404).end("Not found");
    } catch (err) {
      json(res, 400, { error: err.message || "Request failed" });
    }
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  return {
    port,
    url: `http://127.0.0.1:${port}/card?t=${openToken}`,
    close: () => server.close(),
  };
}

function cookieOk(req, expected) {
  const raw = req.headers.cookie || "";
  return raw.split(";").some((part) => part.trim() === `lumos=${expected}`);
}

function json(res, status, body) {
  res.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" });
  res.end(JSON.stringify(body));
}

function readJson(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    req.on("data", (chunk) => chunks.push(chunk));
    req.on("end", () => {
      try {
        resolve(chunks.length ? JSON.parse(Buffer.concat(chunks).toString("utf8")) : {});
      } catch (err) {
        reject(err);
      }
    });
    req.on("error", reject);
  });
}
