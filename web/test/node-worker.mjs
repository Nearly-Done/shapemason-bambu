// Runs web/worker.js in a Node worker thread as a browser would run it in a module worker: the
// same `self`, `self.location`, `onmessage` and `postMessage`. Node already has fetch, crypto and
// WebAssembly. Test use only.
import { parentPort, workerData } from "node:worker_threads";

globalThis.self = globalThis;
self.location = new URL(workerData.url);
self.postMessage = (message) => parentPort.postMessage(message);
await import(workerData.file);
// Messages wait on the port until this listener starts it, so none is lost while loading.
parentPort.on("message", (data) => self.onmessage({ data }));
