// Local stand-in for the website, to exercise window.fazoDesktop with the debug-only override:
//
//   node test/serve.mjs                  # http://127.0.0.1:3400
//   FAZO_DEV_URL=http://127.0.0.1:3400 npm run tauri dev
//
// Every request is logged with its User-Agent; the page reports its results to /beacon.
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const port = Number(process.env.PORT || 3400);
const page = (name) => readFileSync(join(here, name));

const server = createServer((req, res) => {
  const url = new URL(req.url, `http://${req.headers.host}`);
  const ua = req.headers["user-agent"] || "";
  if (url.pathname === "/beacon") {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      console.log(`[beacon] ${body}`);
      res.writeHead(204).end();
    });
    return;
  }
  console.log(`[req] ${req.method} ${url.pathname}${url.search} ua=${JSON.stringify(ua)}`);
  if (url.pathname === "/" || url.pathname === "/index.html") {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" }).end(page("index.html"));
  } else if (url.pathname === "/second.html") {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" }).end(page("second.html"));
  } else if (url.pathname === "/download") {
    const name = url.searchParams.get("name") || "fazo-test.txt";
    res
      .writeHead(200, {
        "content-type": "text/plain; charset=utf-8",
        "content-disposition": `attachment; filename="${name.replace(/"/g, "")}"`,
      })
      .end(`Fazo desktop download test\n${new Date().toISOString()}\n`);
  } else if (url.pathname === "/inline.pdf") {
    res.writeHead(200, { "content-type": "text/plain" }).end("inline file");
  } else if (url.pathname === "/slow") {
    // A slow API answer (cold serverless function), for window.open after await.
    setTimeout(() => res.writeHead(200, { "content-type": "application/json" }).end('{"url":"ok"}'), Number(url.searchParams.get("ms") || 3000));
  } else if (url.pathname === "/icon.svg") {
    res.writeHead(200, { "content-type": "image/svg+xml" }).end('<svg xmlns="http://www.w3.org/2000/svg"/>');
  } else {
    res.writeHead(404).end("not found");
  }
});
server.listen(port, "127.0.0.1", () => console.log(`test site on http://127.0.0.1:${port}`));
