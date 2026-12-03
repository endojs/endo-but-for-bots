// @ts-check
import { openIndexedStore } from './indexed-store.mjs';
import { runVm } from './vm-worker.mjs';

const name = 'pigiron-dense-byte-hardening';
const phase = new URL(location.href).searchParams.get('phase');
const command = {
  seed: 'denseByteSeed',
  harden: 'denseByteHarden',
  verify: 'denseByteVerify',
}[phase ?? ''];
if (!command) throw Error('unknown dense browser fixture phase');
const module = await WebAssembly.compileStreaming(
  fetch('/pigiron-browser.wasm'),
);
const pages = new Set();
let reads = 0;
let writes = 0;
let writtenBytes = 0;
let largestFrame = 0;
const store = await openIndexedStore({
  name,
  vat: 'dense',
  trace({ op, access, store, key, bytes }) {
    if (
      store !== 'points' ||
      !Array.isArray(key) ||
      key[1] !== 1 ||
      typeof key[2] !== 'string' ||
      key[2].length !== 26 ||
      !key[2].startsWith('05')
    ) {
      return;
    }
    if (op === 'read' && access === 'get') reads += 1;
    if (op === 'publish' && access === 'put') {
      writes += 1;
      pages.add(key[2]);
      writtenBytes += bytes ?? 0;
    }
  },
});

try {
  const started = performance.now();
  const result = await runVm(
    module,
    store,
    { command },
    {
      observe({ bytes }) {
        largestFrame = Math.max(largestFrame, bytes);
      },
    },
  );
  const elapsedMs = performance.now() - started;
  if (
    phase === 'seed' &&
    (result.state.revision !== 'populated-25' ||
      writes !== 25_600 ||
      pages.size !== writes ||
      writtenBytes !== 104_857_600)
  ) {
    throw Error(
      `expected 25,600 distinct backing pages at populated-25, got ${pages.size} pages, ${writes} writes, ${writtenBytes} bytes at ${result.state.revision}`,
    );
  }
  if (
    phase === 'harden' &&
    (result.state.revision !== 'hardened' ||
      result.fuel.consumed !== 22 ||
      reads !== 0 ||
      writes !== 0)
  ) {
    throw Error(
      `expected cold hardening at 22 credits with no backing-page I/O, got ${result.fuel.consumed} credits, ${reads} reads, ${writes} writes at ${result.state.revision}`,
    );
  }
  if (phase === 'verify') {
    const payload = result.state.batches[0][0].payload;
    if (
      payload.length !== 1 ||
      payload[0] !== 77 ||
      reads === 0 ||
      writes !== 1
    ) {
      throw Error(
        `expected the updated alias payload and one backing-page write, got ${payload}, ${reads} reads, ${writes} writes`,
      );
    }
  }
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({
      ok: true,
      evidence: {
        result,
        elapsedMs,
        reads,
        writes,
        writtenBytes,
        largestFrame,
      },
    }),
  });
} catch (error) {
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({ ok: false, error: String(error) }),
  });
} finally {
  store.close();
}
