#!/usr/bin/env node
// The web build as a program: each line on standard input goes to the plugin's worker as one
// message, and its reply comes back as one line. `tests/web.rs` runs the protocol's conformance
// checks and the native comparison through it. Requires `make web`.
//
// The relay is also the web host for files: a worker can't touch the file system, so it reads
// the files an `export` names by path and sends them inline, and writes an inline result to the
// `output` path the request gave, as the web app does with downloads (spec/web.md).
import { readFile, writeFile } from "node:fs/promises";
import { createInterface } from "node:readline";

import { serve, startWorker } from "./host.mjs";

const server = await serve();
const worker = startWorker(server.url);

async function relay(line) {
  let request;
  try {
    request = JSON.parse(line);
  } catch {
    return worker.send(line);
  }
  let output = null;
  const params = request?.params;
  if (request?.method === "export" && params && typeof params === "object") {
    for (const [key, file] of Object.entries(params.files ?? {})) {
      if (file?.path) params.files[key] = { base64: (await readFile(file.path)).toString("base64") };
    }
    output = params.output ?? null;
    delete params.output;
    line = JSON.stringify(request);
  }
  const reply = await worker.send(line);
  if (!output) return reply;
  const response = JSON.parse(reply);
  if (response.result?.file?.base64 !== undefined) {
    await writeFile(output, Buffer.from(response.result.file.base64, "base64"));
    response.result.file = { path: output };
  }
  return JSON.stringify(response);
}

for await (const line of createInterface({ input: process.stdin })) {
  if (!line.trim()) continue;
  process.stdout.write(`${await relay(line)}\n`);
}
await worker.terminate();
await server.close();
