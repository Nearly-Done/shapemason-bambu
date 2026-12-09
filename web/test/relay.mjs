#!/usr/bin/env node
// The web build as a program: each line on standard input goes to the plugin's worker as one
// message, and its reply comes back as one line, unchanged. `tests/web.rs` runs the protocol's
// conformance checks (in inline mode, as a web host sends files) and the native comparison
// through it. Requires `make web`.
import { createInterface } from "node:readline";

import { serve, startWorker } from "./host.mjs";

const server = await serve();
const worker = startWorker(server.url);

for await (const line of createInterface({ input: process.stdin })) {
  if (!line.trim()) continue;
  process.stdout.write(`${await worker.send(line)}\n`);
}
await worker.terminate();
await server.close();
