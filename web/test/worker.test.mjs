// The plugin's worker as a web host sees it: messages in, messages out, preset packs fetched from
// a local server. Needs `make web` (run by `make web/test`).
import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";

import { serve, startWorker, webDir } from "./host.mjs";

const req = (id, method, params = {}) => JSON.stringify({ protocol: 1, id, method, params });
const P2S = "Bambu Lab P2S 0.4 nozzle";

let server;
before(async () => {
  server = await serve();
});
after(() => server.close());

test("leaves discovery out of its manifest and refuses it", async () => {
  const w = startWorker(server.url);
  const manifest = JSON.parse(await w.send(req(1, "manifest")));
  assert.equal(manifest.result.id, "bambu");
  assert.ok(!manifest.result.capabilities.includes("discovery"));
  const discover = JSON.parse(await w.send(req(2, "discover")));
  assert.equal(discover.error.code, "unsupportedMethod");
  await w.terminate();
});

test("names the public repo at the build's tag as its source, in the manifest and the preset index", async () => {
  // `make` exports the tag it built with; an untagged build links the repository itself.
  const repo = "https://github.com/Nearly-Done/shape-studio-bambu";
  const tag = (process.env.SHAPESTUDIO_BAMBU_TAG ?? "").trim();
  const source = tag ? `${repo}/tree/${tag}` : repo;
  const w = startWorker(server.url);
  const manifest = JSON.parse(await w.send(req(1, "manifest")));
  assert.equal(manifest.result.source, source);
  assert.equal(manifest.result.licence, "AGPL-3.0-only");
  await w.terminate();
  const index = JSON.parse(await readFile(join(webDir, "presets/index.json"), "utf8"));
  assert.equal(index.source, source);
  assert.equal(index.licence, "AGPL-3.0-only");
});

test("answers a message that isn't a string as an invalid request", async () => {
  const w = startWorker(server.url);
  for (const message of [{ protocol: 1, id: 1, method: "manifest" }, 42, null]) {
    const reply = await w.send(message);
    assert.equal(typeof reply, "string");
    assert.equal(JSON.parse(reply).error.code, "invalidRequest");
  }
  await w.terminate();
});

test("answers in order, one response per request", async () => {
  const w = startWorker(server.url);
  const replies = await Promise.all([
    w.send(req(7, "manifest")),
    w.send(req(8, "presets", { machine: P2S })),
    w.send(req(9, "machines")),
    w.send("not json"),
  ]);
  assert.deepEqual(
    replies.map((r) => JSON.parse(r).id),
    [7, 8, 9, 0],
  );
  assert.ok(!replies.some((r) => r.endsWith("\n")));
  await w.terminate();
});

test("fetches a family's pack once, when a printer of it is first used", async () => {
  const index = JSON.parse(await readFile(join(webDir, "presets/index.json"), "utf8"));
  const p2s = index.packs.find((p) => p.family === "Bambu Lab P2S");
  const a1 = index.packs.find((p) => p.family === "Bambu Lab A1 mini");
  const path = (p) => `/presets/${p.file}`;
  const before = (p) => server.hits.get(path(p)) ?? 0;
  const [p2sBefore, a1Before] = [before(p2s), before(a1)];

  const w = startWorker(server.url);
  await w.send(req(1, "manifest"));
  await w.send(req(2, "machines"));
  await w.send(req(3, "settingMap", { machine: P2S }));
  assert.equal(before(p2s), p2sBefore, "no pack before presets are needed");

  const presets = JSON.parse(await w.send(req(4, "presets", { machine: P2S })));
  assert.ok(presets.result.materials.length > 50);
  for (const machine of p2s.machines) {
    assert.ok(JSON.parse(await w.send(req(5, "presets", { machine }))).result);
  }
  const purge = JSON.parse(
    await w.send(
      req(6, "purge", {
        machine: P2S,
        slots: [
          { material: "Bambu PLA Basic @BBL P2S", colour: "#FFFFFF" },
          { material: "Bambu PLA Basic @BBL P2S", colour: "#000000" },
        ],
      }),
    ),
  );
  assert.ok(purge.result.matrix[0][1] > 0);
  assert.equal(before(p2s), p2sBefore + 1, "the P2S pack once");
  assert.equal(before(a1), a1Before, "no other family's pack");
  await w.terminate();
});

test("declares host-supplied packs, and never fetches a pack the host added", async () => {
  const w = startWorker(server.url);
  const manifest = JSON.parse(await w.send(req(1, "manifest")));
  assert.deepEqual(manifest.result.presetPacks, { fetches: true });
  assert.equal(manifest.result.slicers[0].name, "Bambu Studio");

  const machine = "Bambu Lab H2S 0.4 nozzle";
  const { needed } = JSON.parse(await w.send(req(2, "presetPack", { machine }))).result;
  assert.match(needed.path, /^presets\/[0-9.]+\/bambu-lab-h2s\.json$/);
  const hitsBefore = server.hits.get(`/${needed.path}`) ?? 0;
  const bytes = await readFile(join(webDir, needed.path));
  const added = JSON.parse(await w.send(req(3, "addPresetPack", { id: needed.id, file: { base64: bytes.toString("base64") } })));
  assert.deepEqual(added.result, {});
  assert.deepEqual(JSON.parse(await w.send(req(4, "presetPack", { machine }))).result, {});
  assert.ok(JSON.parse(await w.send(req(5, "presets", { machine }))).result.materials.length > 50);
  assert.equal(server.hits.get(`/${needed.path}`) ?? 0, hitsBefore, "the host's pack is used, not fetched");
  await w.terminate();
});

test("says so when a pack can't be fetched, and recovers once it can", async () => {
  const w = startWorker(server.url, "?presets=missing/");
  const reply = JSON.parse(await w.send(req(11, "presets", { machine: P2S })));
  assert.equal(reply.id, 11);
  assert.equal(reply.error.code, "internal");
  assert.match(reply.error.message, /presets/);
  assert.ok(JSON.parse(await w.send(req(12, "machines"))).result.machines.length >= 64);
  await w.terminate();

  const good = startWorker(server.url, `?presets=${encodeURIComponent(`${server.url}presets/`)}`);
  assert.ok(JSON.parse(await good.send(req(13, "presets", { machine: P2S }))).result);
  await good.terminate();
});

test("refuses a pack from another Bambu Studio release", async () => {
  const index = JSON.parse(await readFile(join(webDir, "presets/index.json"), "utf8"));
  const p2s = index.packs.find((p) => p.family === "Bambu Lab P2S");
  const pack = JSON.parse(await readFile(join(webDir, "presets", p2s.file), "utf8"));
  pack.bambuStudio = "01.00.00.00";
  // Serve the altered pack from a folder of its own.
  const dir = await mkdtemp(join(tmpdir(), "bambu-packs-"));
  await mkdir(join(dir, p2s.file, ".."), { recursive: true });
  await writeFile(join(dir, p2s.file), JSON.stringify(pack));
  const stale = await serve(dir);
  const w = startWorker(server.url, `?presets=${encodeURIComponent(stale.url)}`);
  const reply = JSON.parse(await w.send(req(21, "presets", { machine: P2S })));
  assert.equal(reply.error.code, "internal");
  assert.match(reply.error.message, /01\.00\.00\.00/);
  await w.terminate();
  await stale.close();
});

test("the pack sizes in spec/web.md are the built packs' sizes", async () => {
  const index = JSON.parse(await readFile(join(webDir, "presets/index.json"), "utf8"));
  const spec = await readFile(new URL("../../spec/web.md", import.meta.url), "utf8");
  const recorded = new Map(
    [...spec.matchAll(/^\| (Bambu Lab [^|]+?) \| ([\d,]+) \| ([\d,]+) \|/gm)].map((m) => [
      m[1],
      [Number(m[2].replaceAll(",", "")), Number(m[3].replaceAll(",", ""))],
    ]),
  );
  assert.equal(recorded.size, index.packs.length, "one row per pack");
  for (const p of index.packs) {
    assert.deepEqual(recorded.get(p.family), [p.bytes, p.gzipBytes], `${p.family}: update spec/web.md`);
  }
});
