// @ts-check
import { openIndexedStore } from './indexed-store.mjs';
import { decodeTransfer, transferWire } from './transfer-fixture.mjs';
import { runVm } from './vm-worker.mjs';

/** @import { TraceEvent, Transfer } from './indexed-store.mjs' */
/** @import { WireTransfer } from './transfer-fixture.mjs' */

const parameters = new URL(location.href).searchParams;
const phase = parameters.get('phase');
const profile = parameters.get('profile') ?? 'async';
const database = `pigiron-browser-vm-${profile}`;
const fixture = await fetch(`/native.json?profile=${profile}`).then(response =>
  response.json(),
);
const module = await WebAssembly.compileStreaming(
  fetch('/pigiron-browser.wasm'),
);
const encoder = new TextEncoder();
const pendingPrefix = encoder.encode('script-async-pending/');
const patternPrefix = encoder.encode('script-async-binding-iterator/');
const coldReadPrefix = {
  async: encoder.encode('script-async-frame/'),
  protected: pendingPrefix,
  bindings: encoder.encode('script-scope/'),
  iterators: encoder.encode('script-promise-all/'),
  binary: new Uint8Array([5]),
  map: new Uint8Array([0x12]),
  patterns: patternPrefix,
}[profile];
const coldReadSpace = ['binary', 'map'].includes(profile) ? 1 : 3;
const captureName = encoder.encode('count');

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

/** @param {(image: Transfer) => Promise<boolean>} authorize */
async function checkMalformedPatternCheckpoint(authorize) {
  const valuePrefix = encoder.encode('script-async-value/');
  for (const [name, prefix, index, diagnostic] of /** @type {const} */ ([
    ['done-byte', patternPrefix, 1, 'offset or done bit'],
    ['key-operand', valuePrefix, 3, 'unexpected binding operand kind'],
  ])) {
    const image = structuredClone(
      /** @type {WireTransfer} */ (fixture.nativeExport),
    );
    const slot = image.points.find(
      ([[space, key]]) =>
        space === 3 &&
        key.length === prefix.length + 12 &&
        prefix.every((byte, offset) => key[offset] === byte) &&
        key.at(-1) === index,
    );
    if (!slot) throw Error(`expected persisted ${name} slot`);
    if (name === 'done-byte') slot[1][4] = 2;
    else slot[1] = [0]; // A valid undefined Value in a converted-key slot.

    const corrupt = await openIndexedStore({
      name: `${database}-corrupt-${name}`,
      vat: image.lineage,
    });
    try {
      const imported = await corrupt.importCheckpoint(
        decodeTransfer(image),
        authorize,
      );
      if (imported.status !== 'committed') {
        throw Error(`could not install malformed ${name} fixture`);
      }
      const before = transferWire(await corrupt.exportCheckpoint('pending'));
      const result = await runVm(module, corrupt, {
        command: 'probeCorrupt',
        profile,
      });
      const after = transferWire(await corrupt.exportCheckpoint('pending'));
      if (
        !result.error.includes(diagnostic) ||
        canonical(result.state) !== canonical(fixture.control.seed.state) ||
        canonical(before) !== canonical(after)
      ) {
        throw Error(`malformed ${name} was not rejected safely`);
      }
    } finally {
      corrupt.close();
    }
  }
}

/** @type {Record<string, unknown>} */
const evidence = {};

try {
  const vats = phase === 'abort' ? [] : ['immediate', 'delayed', 'retry'];
  for (const vat of vats) {
    /** @type {TraceEvent[]} */
    const trace = [];
    /** @type {{direction: string, bytes: number, op?: string}[]} */
    const transport = [];
    const store = await openIndexedStore({
      name: database,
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
          {
            command: phase,
            profile,
            shortBudget,
            shortSetupBudget:
              vat === 'retry' && profile === 'patterns'
                ? fixture.retry.seed.setupExhausted.initial
                : undefined,
          },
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
                    space === coldReadSpace &&
                    coldReadPrefix.every(
                      (byte, index) => key[index] === byte,
                    ) &&
                    (profile !== 'bindings' ||
                      captureName.every(
                        (byte, index) =>
                          key[key.length - captureName.length + index] === byte,
                      )),
                )
              ) {
                return;
              }
              delayed = true;
              const count = trace.length;
              await new Promise(resolve => setTimeout(resolve, 50));
              if (trace.length !== count) {
                throw Error(
                  'additional VM store work overtook the delayed point read',
                );
              }
              const independent = await openIndexedStore({
                name: database,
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
          throw Error('fixture missed the cold point read');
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
      name: database,
      vat: 'browser-to-native',
    });
    try {
      const observation = await runVm(module, source, {
        command: 'seed',
        profile,
      });
      if (canonical(observation) !== canonical(fixture.control.seed)) {
        throw Error('browser transfer source does not match the native seed');
      }
      evidence.browserExport = transferWire(
        await source.exportCheckpoint('pending'),
      );
    } finally {
      source.close();
    }
  } else if (phase === 'abort' || phase === 'resume' || phase === 'verify') {
    const target = await openIndexedStore({
      name: database,
      vat: 'native-to-browser',
    });
    try {
      if (
        phase ===
        (['protected', 'patterns'].includes(profile) ? 'abort' : 'resume')
      ) {
        /** @param {Transfer} image */
        const authorize = async image => {
          const check = await runVm(module, target, {
            command: 'validateTransfer',
            profile,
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
        if (
          [
            'protected',
            'bindings',
            'iterators',
            'binary',
            'map',
            'patterns',
          ].includes(profile)
        ) {
          const wrongHistory = structuredClone(
            /** @type {WireTransfer} */ (fixture.nativeExport),
          );
          const ancestor = wrongHistory.history.find(
            entry =>
              entry.parent === null &&
              entry.head.revision !== wrongHistory.head.revision,
          );
          if (!ancestor) throw Error('expected a non-leaf checkpoint revision');
          const otherFormat = { map: '6', patterns: '7' }[profile] ?? '3';
          ancestor.head.formatVersion = otherFormat;
          const profileMismatch = structuredClone(fixture.nativeExport);
          // Keep the identity and bytes of every artifact valid while changing
          // the checkpoint profile consistently across the entire history.
          profileMismatch.head.formatVersion = otherFormat;
          for (const entry of profileMismatch.history) {
            entry.head.formatVersion = otherFormat;
          }
          const mismatchCheck = await runVm(module, target, {
            command: 'validateTransfer',
            profile,
            transfer: profileMismatch,
          });
          if (
            mismatchCheck.valid ||
            !mismatchCheck.error.includes('artifact profile')
          ) {
            throw Error(
              'transfer validator accepted artifacts for the wrong profile',
            );
          }
          for (const invalid of [wrongHistory, profileMismatch]) {
            const rejected = await target.importCheckpoint(
              decodeTransfer(invalid),
              authorize,
            );
            if (
              rejected.status !== 'failed' ||
              (await target.request({ id: 2, op: 'open' })).status !== 'fresh'
            ) {
              throw Error('invalid transfer profile exposed an imported head');
            }
          }
        }
        if (profile === 'patterns') {
          await checkMalformedPatternCheckpoint(authorize);
          evidence.corruptPatternSlotsRejected = true;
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
      if (phase === 'abort') {
        const before = transferWire(await target.exportCheckpoint('pending'));
        const pending = before.points.filter(
          ([point]) =>
            point[0] === 3 &&
            (profile === 'patterns' ? patternPrefix : pendingPrefix).every(
              (byte, index) => point[1][index] === byte,
            ),
        );
        if (pending.length !== (profile === 'patterns' ? 8 : 2)) {
          throw Error('unexpected number of suspended execution records');
        }
        const exhausted = fixture.retry.resume.exhausted;
        const observation = await runVm(module, target, {
          command: phase,
          profile,
          shortBudget: exhausted.initial,
        });
        const after = transferWire(await target.exportCheckpoint('pending'));
        if (
          canonical(observation) !==
            canonical({ exhausted, state: fixture.control.seed.state }) ||
          canonical(after) !== canonical(before)
        ) {
          throw Error('exhausted delivery changed the imported checkpoint');
        }
        evidence.nativeToBrowser = observation;
      } else {
        const observation = await runVm(module, target, {
          command: phase,
          profile,
        });
        if (canonical(observation) !== canonical(fixture.control[phase])) {
          throw Error(
            'native-to-browser transfer did not preserve resume parity',
          );
        }
        evidence.nativeToBrowser = observation;
      }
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
