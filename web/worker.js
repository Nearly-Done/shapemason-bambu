// The Bambu Lab plugin's browser worker (spec/web.md). Copyright (C) 2026 Nearly Done.
// Licensed under the GNU AGPL v3.0 only; see NOTICE.md. Source:
// https://github.com/Nearly-Done/shape-studio-bambu
//
// Start it as a module worker:
//
//   new Worker(new URL("worker.js?wasm=<url>&presets=<url>", base), { type: "module" })
//
// `wasm` is the plugin module's URL and `presets` the folder holding the preset packs (the output
// of `make web`, `presets/`); both resolve against the worker's own URL and default to
// `shapestudio-plugin-bambu.wasm` and `presets/` beside it. Then speak the plugin protocol over
// messages (PROTOCOL.md, "Over messages (browser workers)"): post one request as a JSON string,
// get one response string back, in order. When a request names a printer whose family's presets
// aren't loaded yet, the worker fetches that family's pack from `presets` first, once per family.
// A host may instead supply packs itself with the protocol's `presetPack` and `addPresetPack`
// (the manifest's `presetPacks`); a pack the host added is never fetched.

const config = new URL(self.location.href).searchParams;
const wasmUrl = new URL(config.get("wasm") ?? "shapestudio-plugin-bambu.wasm", self.location.href);
const presetsUrl = new URL(withSlash(config.get("presets") ?? "presets/"), self.location.href);

function withSlash(url) {
  return url.endsWith("/") ? url : `${url}/`;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** The running module and the packs it holds; rebuilt after a trap. */
let plugin = null;

async function start() {
  let instance;
  const imports = {
    host: {
      random(ptr, len) {
        crypto.getRandomValues(new Uint8Array(instance.exports.memory.buffer, ptr, len));
      },
      now: () => Date.now(),
    },
  };
  const response = await fetch(wasmUrl);
  if (!response.ok) throw new Error(`${wasmUrl}: ${response.status}`);
  ({ instance } = await WebAssembly.instantiate(await response.arrayBuffer(), imports));
  return { exports: instance.exports, packs: new Set() };
}

/** Call an export with bytes in; give its return value and the output it left. */
function call(exports, name, bytes) {
  const ptr = exports.alloc(bytes.length);
  new Uint8Array(exports.memory.buffer, ptr, bytes.length).set(bytes);
  let ret;
  try {
    ret = exports[name](ptr, bytes.length);
  } finally {
    exports.dealloc(ptr, bytes.length);
  }
  // Every export but alloc returns the length of the output it left (0 for none).
  return { ret, output: () => decoder.decode(new Uint8Array(exports.memory.buffer, exports.output(), ret)) };
}

function failure(message, code, text) {
  let id = 0;
  try {
    id = JSON.parse(message).id ?? 0;
  } catch {
    // Not JSON: the plugin would have refused it anyway.
  }
  return JSON.stringify({ id, error: { code, message: text } });
}

async function ensurePack(p, file) {
  if (p.packs.has(file)) return;
  const url = new URL(file, presetsUrl);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url} answered ${response.status}`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  const refused = call(p.exports, "add_pack", bytes);
  if (refused.ret !== 0) throw new Error(refused.output());
  p.packs.add(file);
}

async function answer(message) {
  // The protocol carries strings only; anything else is answered as a request that isn't one.
  const text = typeof message === "string" ? message : "";
  try {
    plugin ??= await start();
  } catch (e) {
    return failure(text, "internal", `The Bambu Lab plugin couldn't start: ${e.message}`);
  }
  const bytes = encoder.encode(text);
  try {
    const needed = call(plugin.exports, "pack_needed", bytes);
    const file = needed.output();
    if (file) {
      try {
        await ensurePack(plugin, file);
      } catch (e) {
        return failure(text, "internal", `Couldn't load the Bambu Lab presets for this printer: ${e.message}`);
      }
    }
    return call(plugin.exports, "handle", bytes).output();
  } catch (e) {
    // A trap (a panic in the plugin): answer, and start afresh on the next request.
    plugin = null;
    return failure(text, "internal", `The Bambu Lab plugin failed: ${e.message}`);
  }
}

// One request at a time, answered in the order they came.
let queue = Promise.resolve();
self.onmessage = (event) => {
  queue = queue.then(() => answer(event.data)).then((reply) => self.postMessage(reply));
};
