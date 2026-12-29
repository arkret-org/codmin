#!/usr/bin/env node

import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { createGzip } from "node:zlib";
import { extname, join, normalize, resolve, sep } from "node:path";

const root = resolve(process.argv[2] || "dist");
const port = Number(process.argv[3] || "4173");
// Match the deployment entrypoint without baking a CI origin into the bundle.
const coauthPublicUrl = process.env.COAUTH_PUBLIC_URL;

const types = new Map([
  [".css", "text/css; charset=utf-8"],
  [".html", "text/html; charset=utf-8"],
  [".js", "text/javascript; charset=utf-8"],
  [".json", "application/json; charset=utf-8"],
  [".svg", "image/svg+xml"],
  [".wasm", "application/wasm"],
]);

function fileFor(urlPath) {
  const decoded = decodeURIComponent(urlPath.split("?")[0] || "/");
  const clean = normalize(decoded).replace(/^(\.\.[/\\])+/, "");
  const candidate = resolve(join(root, clean));
  if (!candidate.startsWith(root + sep) && candidate !== root) {
    return join(root, "index.html");
  }
  if (existsSync(candidate) && statSync(candidate).isFile()) {
    return candidate;
  }
  return join(root, "index.html");
}

const server = createServer((req, res) => {
  if (req.url?.split("?")[0] === "/config.json" && coauthPublicUrl) {
    res.writeHead(200, { "Content-Type": "application/json; charset=utf-8" });
    res.end(JSON.stringify({ coauth_public_url: coauthPublicUrl }));
    return;
  }
  const file = fileFor(req.url || "/");
  const contentType = types.get(extname(file)) || "application/octet-stream";
  const headers = { "Content-Type": contentType, Vary: "Accept-Encoding" };
  if (file.endsWith(".wasm") && existsSync(file + ".br")
      && /(?:^|,)\s*br\s*(?:,|$)/i.test(req.headers["accept-encoding"] || "")) {
    res.writeHead(200, { ...headers, "Content-Encoding": "br" });
    if (req.method === "HEAD") return res.end();
    return createReadStream(file + ".br").pipe(res);
  }
  const gzip = /(?:^|,)\s*gzip\s*(?:,|$)/i.test(req.headers["accept-encoding"] || "")
    && types.has(extname(file)) && statSync(file).size >= 1024;
  if (gzip) headers["Content-Encoding"] = "gzip";
  res.writeHead(200, headers);
  if (req.method === "HEAD") return res.end();
  const source = createReadStream(file);
  (gzip ? source.pipe(createGzip()) : source).pipe(res);
});

server.listen(port, "127.0.0.1", () => {
  console.log(`serving ${root} on http://127.0.0.1:${port}`);
});
