// A stand-in web host for tests: serves the `make web` output (target/web) over HTTP on
// localhost, and runs the plugin's worker against it. Test use only.
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { dirname, join, normalize, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Worker } from "node:worker_threads";

const here = dirname(fileURLToPath(import.meta.url));
export const webDir = resolve(process.env.BAMBU_WEB_DIR ?? join(here, "../../target/web"));

const types = { ".wasm": "application/wasm", ".js": "text/javascript", ".json": "application/json" };

/** Serve `root` on 127.0.0.1; `hits` counts requests by path. */
export async function serve(root = webDir) {
  const hits = new Map();
  const server = createServer(async (req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
    hits.set(path, (hits.get(path) ?? 0) + 1);
    const file = normalize(join(root, path));
    if (!file.startsWith(root)) return res.writeHead(403).end();
    try {
      const body = await readFile(file);
      res.writeHead(200, { "content-type": types[file.slice(file.lastIndexOf("."))] ?? "application/octet-stream" });
      res.end(body);
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  const url = `http://127.0.0.1:${server.address().port}/`;
  return { url, hits, close: () => new Promise((ok) => server.close(ok)) };
}

/** Start the plugin worker as served from `base`; `query` is its URL's query string. */
export function startWorker(base, query = "") {
  const worker = new Worker(join(here, "node-worker.mjs"), {
    workerData: { url: new URL(`worker.js${query}`, base).href, file: join(webDir, "worker.js") },
  });
  const waiting = [];
  worker.on("message", (m) => waiting.shift()?.resolve(m));
  worker.on("error", (e) => waiting.splice(0).forEach((w) => w.reject(e)));
  return {
    /** Post one message; resolves with the worker's reply. */
    send(message) {
      return new Promise((resolve, reject) => {
        waiting.push({ resolve, reject });
        worker.postMessage(message);
      });
    },
    terminate: () => worker.terminate(),
  };
}
