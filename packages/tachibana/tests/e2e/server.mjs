import { createReadStream, statSync } from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const pkgRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const port = Number(process.env.PORT ?? "4173");
const sudachiPath = process.env.TACHIBANA_SUDACHI_DICTIONARY;

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json; charset=utf-8",
  ".map": "application/json; charset=utf-8",
};

// Intentionally omits COOP/COEP headers to verify opfs-sahpool works on standard websites.
const server = http.createServer((req, res) => {
  const url = new URL(req.url ?? "/", `http://127.0.0.1:${port}`);

  if (url.pathname === "/__sudachi.dic" && sudachiPath) {
    try {
      const stat = statSync(sudachiPath);
      res.writeHead(200, {
        "Content-Type": "application/octet-stream",
        "Content-Length": String(stat.size),
      });
      createReadStream(sudachiPath).pipe(res);
    } catch {
      res.writeHead(404).end("Sudachi dictionary not found");
    }
    return;
  }

  const rel = decodeURIComponent(url.pathname).replace(/^\/+/, "");
  const fullPath = path.resolve(pkgRoot, rel);
  if (!fullPath.startsWith(pkgRoot + path.sep)) {
    res.writeHead(403).end("Forbidden");
    return;
  }

  try {
    const stat = statSync(fullPath);
    if (!stat.isFile()) {
      res.writeHead(404).end("Not found");
      return;
    }
    const ext = path.extname(fullPath);
    res.writeHead(200, {
      "Content-Type": MIME[ext] ?? "application/octet-stream",
      "Content-Length": String(stat.size),
      "Cache-Control": "no-store",
    });
    createReadStream(fullPath).pipe(res);
  } catch {
    res.writeHead(404).end("Not found");
  }
});

server.listen(port, "127.0.0.1", () => {
  console.log(`E2E static server listening on http://127.0.0.1:${port}`);
});
