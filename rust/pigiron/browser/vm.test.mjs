// @ts-check
import { openIndexedStore } from './indexed-store.mjs';
import { decodeTransfer, transferWire } from './transfer-fixture.mjs';
import { runVm } from './vm-worker.mjs';

/** @import { TraceEvent, Transfer } from './indexed-store.mjs' */
/** @import { WireTransfer } from './transfer-fixture.mjs' */

const phase = new URL(location.href).searchParams.get('phase');
const fixture = await fetch('/native.json').then(response => response.json());
const module = await WebAssembly.compileStreaming(
  fetch('/pigiron-browser.wasm'),
);
const framePrefix = new TextEncoder().encode('script-async-frame/');

/** @param {unknown} value */
const canonical = value =>
  JSON.stringify(value, (_, field) =>
    field && typeof field === 'object' && !Array.isArray(field)
      ? Object.fromEntries(
          Object.entries(field).sort(([left], [right]) =>
            left.localeCompare(right),
          ),
        )
      : field,
  );

/** @type {Record<string, unknown>} */
const evidence = {};

try {
  for (const vat of ['immediate', 'delayed', 'retry']) {
    /** @type {TraceEvent[]} */
    const trace = [];
    /** @type {{direction: string, bytes: number, op?: string}[]} */
    const transport = [];
    const store = await openIndexedStore({
      name: 'pigiron-browser-vm',
      vat,
      trace: event => trace.push(event),
    });
    let delayed = false;
    let result;
    const shortBudget =
      vat === 'retry' ? fixture.retry.resume.exhausted.initial : undefined;
    try {
      if (phase === 'seed' || phase === 'resume' || phase === 'verify') {
        result = await runVm(
          module,
          store,
          { command: phase, shortBudget },
          {
            observe: event => transport.push(event),
            async beforeReply(request) {
              if (
                vat === 'immediate' ||
                phase !== 'resume' ||
                delayed ||
                request.op !== 'read' ||
                !request.keys.some(
                  ([space, key]) =>
                    space === 3 &&
                    framePrefix.every((byte, index) => key[index] === byte),
                )
              ) {
                return;
              }
              delayed = true;
              const count = trace.length;
              await new Promise(resolve => setTimeout(resolve, 50));
              if (trace.length !== count) {
                throw Error(
                  'additional VM store work overtook the delayed continuation point',
                );
              }
              const independent = await openIndexedStore({
                name: 'pigiron-browser-vm',
                vat,
              });
              try {
                const response = await independent.request({
                  id: 0,
                  op: 'open',
                });
                if (
                  response.status !== 'open' ||
                  response.head.revision !== 'pending'
                ) {
                  throw Error(
                    'unpublished settlement was visible on a second connection',
                  );
                }
              } finally {
                independent.close();
              }
            },
          },
        );
        if (phase === 'resume' && vat !== 'immediate' && !delayed) {
          throw Error('fixture missed the cold Async continuation read');
        }
        const expected = (vat === 'retry' ? fixture.retry : fixture.control)[
          phase
        ];
        if (canonical(result) !== canonical(expected)) {
          throw Error(
            `VM parity mismatch in ${vat}/${phase}\n${canonical(result)}\n${canonical(expected)}`,
          );
        }
      } else {
        throw Error('unexpected test phase');
      }
    } finally {
      store.close();
    }
    evidence[vat] = { result, delayed, trace, transport };
  }
  if (phase === 'seed') {
    // Freeze the fixture source after seed; the harness waits for this browser
    // process to exit before executing the native destination.
    const source = await openIndexedStore({
      name: 'pigiron-browser-vm',
      vat: 'browser-to-native',
    });
    try {
      const observation = await runVm(module, source, { command: 'seed' });
      if (canonical(observation) !== canonical(fixture.control.seed)) {
        throw Error('browser transfer source does not match the native seed');
      }
      evidence.browserExport = transferWire(
        await source.exportCheckpoint('pending'),
      );
    } finally {
      source.close();
    }
  } else if (phase === 'resume' || phase === 'verify') {
    const target = await openIndexedStore({
      name: 'pigiron-browser-vm',
      vat: 'native-to-browser',
    });
    try {
      if (phase === 'resume') {
        /** @param {Transfer} image */
        const authorize = async image => {
          const check = await runVm(module, target, {
            command: 'validateTransfer',
            transfer: transferWire(image),
          });
          return check.valid === true;
        };
        const malformed = structuredClone(
          /** @type {WireTransfer} */ (fixture.nativeExport),
        );
        const artifact = malformed.points.find(([point]) => point[0] === 2);
        if (!artifact)
          throw Error('expected an artifact in the native fixture');
        artifact[1][0] ^= 1;
        const rejected = await target.importCheckpoint(
          decodeTransfer(malformed),
          authorize,
        );
        if (
          rejected.status !== 'failed' ||
          (await target.request({ id: 0, op: 'open' })).status !== 'fresh'
        ) {
          throw Error('failed artifact validation exposed an imported head');
        }
        const incompatible = structuredClone(fixture.nativeExport);
        incompatible.head.formatVersion = '99';
        const refused = await target.importCheckpoint(
          decodeTransfer(incompatible),
          authorize,
        );
        if (
          refused.status !== 'failed' ||
          (await target.request({ id: 1, op: 'open' })).status !== 'fresh'
        ) {
          throw Error('incompatible transfer exposed an imported head');
        }
        const imported = await target.importCheckpoint(
          decodeTransfer(fixture.nativeExport),
          authorize,
        );
        if (
          imported.status !== 'committed' ||
          imported.checkpoint.revision !== 'pending'
        ) {
          throw Error(
            'native checkpoint import did not install the original revision',
          );
        }
      }
      const observation = await runVm(module, target, { command: phase });
      if (canonical(observation) !== canonical(fixture.control[phase])) {
        throw Error(
          'native-to-browser transfer did not preserve resume parity',
        );
      }
      evidence.nativeToBrowser = observation;
    } finally {
      target.close();
    }
  }
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({ ok: true, evidence }),
  });
} catch (error) {
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({ ok: false, error: String(error), evidence }),
  });
}
