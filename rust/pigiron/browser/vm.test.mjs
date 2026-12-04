// @ts-check
import {
  checkForInPoints,
  damageForInImage,
  forInDamageCases,
  forInPoints,
} from './for-in-checkpoint.mjs';
import { openIndexedStore } from './indexed-store.mjs';
import { checkLargeByteViewsPoints } from './large-byte-views-checkpoint.mjs';
import {
  checkObjectLiteralPoints,
  lateSourceKey,
} from './object-literal-checkpoint.mjs';
import { damagePropertySource } from './regexp-properties-checkpoint.mjs';
import { damageFromCodePointReference } from './string-from-code-point-checkpoint.mjs';
import { checkSpreadPoints } from './spread-checkpoint.mjs';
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
const framePrefix = encoder.encode('script-async-frame/');
const asyncGeneratorFramePrefix = encoder.encode(
  'script-async-generator-frame/',
);
const patternPrefix = encoder.encode('script-async-binding-iterator/');
const finallyPrefix = encoder.encode('script-promise-finally/');
const coldReadPrefix = {
  async: encoder.encode('script-async-frame/'),
  protected: pendingPrefix,
  bindings: encoder.encode('script-scope/'),
  iterators: encoder.encode('script-promise-all/'),
  binary: new Uint8Array([5]),
  'large-byte-views': new Uint8Array([5]),
  proxy62: new Uint8Array([1]),
  'named-async-functions': framePrefix,
  'array-reduction': framePrefix,
  'regexp-properties': framePrefix,
  'string-from-code-point': framePrefix,
  'array-string': framePrefix,
  'bigint-objects': framePrefix,
  'bigint-comparisons': framePrefix,
  'bigint-operators': framePrefix,
  json: framePrefix,
  'object-descriptors': framePrefix,
  map: new Uint8Array([0x12]),
  patterns: patternPrefix,
  'string-iterators': new Uint8Array([0x15]),
  'promise-methods': finallyPrefix,
  'for-in': encoder.encode('script-for-in-cursor/'),
  'bound-functions': encoder.encode('script-bound-function/'),
  spread: encoder.encode('script-spread-builder/'),
  'object-rest-spread': encoder.encode('script-async-object-literal/'),
  'object-methods': encoder.encode('script-method-home/'),
  'exact-math': encoder.encode('script-bound-function/'),
  'array-methods': encoder.encode('script-bound-function/'),
  'guest-symbols': encoder.encode('script-symbol-meta/'),
  exponentiation: framePrefix,
  bitwise: framePrefix,
  'boxed-scalars': framePrefix,
  'durable-set': framePrefix,
  'set-composition': framePrefix,
  'native-errors': framePrefix,
  'aggregate-error': framePrefix,
  generators: framePrefix,
  'promise-combinators': framePrefix,
  'template-literals': framePrefix,
  'uint8array-iteration': framePrefix,
  'base-classes': framePrefix,
  'new-target': framePrefix,
  'derived-classes': framePrefix,
  'reflect-call': framePrefix,
  'arguments-object': framePrefix,
  'public-class-elements': framePrefix,
  'private-class-elements': framePrefix,
  'optional-chains-and-logical-assignment': framePrefix,
  'async-iteration': framePrefix,
  'async-generators': asyncGeneratorFramePrefix,
  'assignment-patterns': encoder.encode('script-async-binding-reference/'),
  coalescing: encoder.encode('script-async-object-literal/'),
}[profile];
const coldReadSpace = [
  'proxy62',
  'binary',
  'large-byte-views',
  'map',
  'string-iterators',
].includes(profile)
  ? 1
  : 3;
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

/** @param {TraceEvent[]} trace @param {string} vat @param {number[]} key */
function readExecutionPoint(trace, vat, key) {
  const encoded = canonical([
    vat,
    3,
    key.map(byte => byte.toString(16).padStart(2, '0')).join(''),
  ]);
  return trace.some(
    event => event.op === 'read' && canonical(event.key) === encoded,
  );
}

// Heap object property keys end in the big-endian UTF-16 property name.
const unrelatedSuffix = Array.from('unrelatedPayload')
  .map(char => char.charCodeAt(0).toString(16).padStart(4, '0'))
  .join('');

/** @param {TraceEvent[]} trace */
function checkUnrelatedPointReads(trace) {
  if (
    trace.some(
      ({ op, key }) =>
        op === 'read' &&
        Array.isArray(key) &&
        key[1] === 1 &&
        typeof key[2] === 'string' &&
        key[2].endsWith(unrelatedSuffix),
    )
  ) {
    throw Error('cold resume read unrelated heap properties');
  }
}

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

/**
 * @param {WireTransfer} image
 * @param {boolean} pending
 */
function checkStringPoints(image, pending) {
  const cursors = image.points.filter(
    ([[space, key]]) => space === 1 && key[0] === 0x14,
  );
  const chunks = image.points.filter(
    ([[space, key]]) => space === 1 && key[0] === 0x15,
  );
  const complete = cursors.filter(
    ([, record]) => record.length === 1 && record[0] === 0,
  );
  if (cursors.length !== 2 || complete.length !== (pending ? 1 : 2)) {
    throw Error(
      'expected one active cursor and one completed alias before settlement',
    );
  }
  if (!pending) {
    if (chunks.length) throw Error('completed iterator retained source chunks');
    return [];
  }
  const active = cursors.find(([, record]) => record[0] === 1);
  const chunkZero = [
    ...Array(255)
      .fill(0x61)
      .flatMap(unit => [0, unit]),
    0xd8,
    0x3d,
  ];
  if (
    !active ||
    canonical(active[1]) !== canonical([1, 0, 0, 1, 2, 0, 0, 0, 255])
  ) {
    throw Error('expected pending cursor at code-unit offset 255 of 258');
  }
  const id = active[0][1].slice(1);
  const expectedChunks = [
    [[1, [0x15, ...id, 0, 0, 0, 0]], chunkZero],
    [
      [1, [0x15, ...id, 0, 0, 0, 1]],
      [0xde, 0x00, 0xd8, 0x00],
    ],
  ];
  if (canonical(chunks) !== canonical(expectedChunks)) {
    throw Error('unexpected persisted UTF-16 chunks around the split pair');
  }
  return id;
}

/** @param {(image: Transfer) => Promise<boolean>} authorize */
async function checkMalformedStringCheckpoint(authorize) {
  const image = /** @type {WireTransfer} */ (fixture.nativeExport);
  const id = checkStringPoints(image, true);
  const cursor = [0x14, ...id];
  const lastChunk = [0x15, ...id, 0, 0, 0, 1];
  const cases = [
    {
      name: 'brand',
      key: [1, ...id],
      record: [0x0c, 0],
      diagnostic: 'invalid object metadata',
      rejectTransfer: true,
    },
    {
      name: 'cursor-framing',
      key: cursor,
      record: [1, 0],
      diagnostic: 'invalid String Iterator cursor',
      rejectTransfer: true,
    },
    {
      name: 'cursor-size',
      key: cursor,
      record: [1, 0, 0, 1, 2, 0, 0, 0, 255, 0],
      diagnostic: 'browser store outcome: corrupt',
      rejectTransfer: true,
      oversized: true,
    },
    {
      name: 'split-pair',
      key: cursor,
      record: [1, 0, 0, 1, 2, 0, 0, 1, 0],
      diagnostic: 'cursor splits a surrogate pair',
    },
    {
      name: 'chunk-missing',
      key: lastChunk,
      record: null,
      diagnostic: 'missing or malformed String Iterator source chunk',
    },
    {
      name: 'chunk-short',
      key: lastChunk,
      record: [0xde, 0],
      diagnostic: 'missing or malformed String Iterator source chunk',
    },
    {
      name: 'chunk-size',
      key: lastChunk,
      record: [0xde, 0, 0xd8, 0, 0, 0],
      diagnostic: 'browser store outcome: corrupt',
      oversized: true,
    },
  ];
  await checkDamagedPoints(image, cases, authorize);
  return cases.length;
}

/**
 * @typedef {{name: string, key: number[], space?: number, record: number[] | null,
 *   diagnostic: string, rejectTransfer?: boolean, oversized?: boolean, unreadKey?: number[]}} DamageCase
 */

/**
 * @param {WireTransfer} image
 * @param {DamageCase[]} cases
 * @param {(image: Transfer) => Promise<boolean>} authorize
 */
async function checkDamagedPoints(image, cases, authorize) {
  for (const {
    name,
    key,
    space = 1,
    record,
    diagnostic,
    rejectTransfer,
    oversized,
    unreadKey,
  } of cases) {
    /** @type {TraceEvent[]} */
    const trace = [];
    const corrupt = await openIndexedStore({
      name: `${database}-corrupt-${name}`,
      vat: image.lineage,
      trace: event => trace.push(event),
    });
    try {
      const imported = await corrupt.importCheckpoint(
        decodeTransfer(image),
        authorize,
      );
      if (imported.status !== 'committed') {
        throw Error(`could not install the valid ${name} fixture`);
      }
      const damaged = await runVm(module, corrupt, {
        command: 'damageFixturePoint',
        profile,
        key,
        space,
        record,
      });
      const before = transferWire(await corrupt.exportCheckpoint('damaged'));
      if (rejectTransfer && (await authorize(decodeTransfer(before)))) {
        throw Error(`transfer accepted malformed fixture point ${name}`);
      }
      trace.length = 0;
      const result = await runVm(module, corrupt, {
        command: 'probeCorrupt',
        profile,
        revision: 'damaged',
      });
      if (unreadKey && readExecutionPoint(trace, image.lineage, unreadKey)) {
        throw Error(`malformed ${name} reached resumed guest work`);
      }
      if (oversized) {
        const idbKey = canonical([
          image.lineage,
          space,
          key.map(byte => byte.toString(16).padStart(2, '0')).join(''),
        ]);
        const reads = trace.filter(
          event =>
            event.op === 'read' &&
            event.access === 'get' &&
            canonical(event.key) === idbKey,
        );
        if (
          !reads.some(event => event.store === 'pointSizes') ||
          reads.some(event => event.store === 'points')
        ) {
          throw Error(`oversized ${name} was read before size validation`);
        }
      }
      const after = transferWire(await corrupt.exportCheckpoint('damaged'));
      if (
        !result.error.includes(diagnostic) ||
        canonical(result.state) !== canonical(damaged) ||
        canonical(before) !== canonical(after)
      ) {
        throw Error(`malformed fixture point ${name} was not rejected safely`);
      }
    } finally {
      corrupt.close();
    }
  }
}

const capabilityPrefix = encoder.encode('script-promise-capability/');
const promiseValuePrefix = encoder.encode('script-promise-value/');
const promiseCatchReference = new Uint8Array([
  7,
  17,
  ...encoder.encode('Promise.prototype.catch'),
]);

/** @param {number[]} key @param {Uint8Array} prefix */
const begins = (key, prefix) =>
  prefix.every((byte, index) => key[index] === byte);

/** @param {WireTransfer} image */
function checkPromisePoints(image) {
  /** @param {number} space @param {number[]} key */
  const read = (space, key) => {
    const expected = canonical([space, key]);
    const point = image.points.find(
      ([identity]) => canonical(identity) === expected,
    );
    if (!point) throw Error('missing Promise fixture point');
    return point[1];
  };
  const scopePrefix = encoder.encode('script-async-scope/');
  const scopes = image.points.filter(
    ([[space, key], record]) =>
      space === 3 && begins(key, scopePrefix) && record[0] === 1,
  );
  const lexicalPrefix = encoder.encode('script-scope/');
  const frameFunctions = [
    'wrapper',
    'valueContinuation',
    'throwContinuation',
  ].map((name, index) => {
    const match = scopes.find(([, scope]) =>
      image.points.some(
        ([[space, key]]) =>
          space === 3 &&
          canonical(key) ===
            canonical([
              ...lexicalPrefix,
              ...scope.slice(1),
              ...encoder.encode(name),
            ]),
      ),
    );
    if (!match) throw Error(`missing suspended scope for ${name}`);
    const binding = read(3, [
      ...lexicalPrefix,
      ...match[1].slice(1),
      ...encoder.encode(name),
    ]);
    if (binding.length !== 10 || binding[0] !== 3 || binding[1] !== 6) {
      throw Error(`expected an initialized function object in ${name}`);
    }
    const id = binding.slice(2);
    const key = [...finallyPrefix, ...id];
    const record = read(3, key);
    if (
      canonical(read(1, [1, ...id])) !== '[13]' ||
      record[0] !== [0, 2, 3][index] ||
      record.length !== (index === 0 ? 25 : 17)
    ) {
      throw Error(
        `invalid suspended native Promise function record for ${name}`,
      );
    }
    return { id, key, record };
  });
  const generic = image.points.filter(
    ([[space, key], record]) =>
      space === 3 &&
      begins(key, capabilityPrefix) &&
      record.length === 25 &&
      record[0] === 1,
  );
  /** @param {number[]} slots @param {number} offset */
  const captureKey = (slots, offset) => [
    ...promiseValuePrefix,
    ...slots.slice(offset, offset + 8),
  ];
  if (
    generic.length !== 3 ||
    !generic.some(([, record]) =>
      [9, 17].every(offset => read(3, captureKey(record, offset))[0] === 7),
    ) ||
    !image.points.some(
      ([[space, key], record]) =>
        space === 3 &&
        begins(key, finallyPrefix) &&
        record.length === 25 &&
        read(3, captureKey(record, 9))[0] === 7,
    )
  ) {
    throw Error('missing generic capabilities or captured native callables');
  }
  const [, firstCapability] = generic[0];
  const resolver = read(3, captureKey(firstCapability, 9));
  if (
    resolver[0] !== 6 ||
    canonical(read(1, [1, ...resolver.slice(1)])) !== '[14]'
  ) {
    throw Error('generic guest resolver lacks exact constructible metadata');
  }
  return {
    wrapper: frameFunctions[0],
    capabilityResult: captureKey(firstCapability, 1),
    resolverMetadata: [1, ...resolver.slice(1)],
    captureKey,
  };
}

/** @param {(image: Transfer) => Promise<boolean>} authorize */
async function checkMalformedPromiseCheckpoint(authorize) {
  const image = /** @type {WireTransfer} */ (fixture.nativeExport);
  const badEndowment = structuredClone(image);
  const endowment = badEndowment.points.find(
    ([[space, key], record]) =>
      space === 3 &&
      begins(key, promiseValuePrefix) &&
      record[0] === 7 &&
      record[1] === 8,
  );
  if (!endowment) throw Error('missing native ByteOut capture');
  endowment[1][endowment[1].length - 1] ^= 1;
  if (await authorize(decodeTransfer(badEndowment))) {
    throw Error(
      'transfer accepted a ByteOut capture with no matching authority',
    );
  }
  const { wrapper, capabilityResult, resolverMetadata, captureKey } =
    checkPromisePoints(image);
  /** @type {DamageCase[]} */
  const cases = [
    {
      name: 'finally-tag',
      key: wrapper.key,
      space: 3,
      record: [255, ...wrapper.record.slice(1)],
      diagnostic: 'invalid Promise finally function record',
      rejectTransfer: true,
    },
    {
      name: 'finally-size',
      key: wrapper.key,
      space: 3,
      record: [...wrapper.record, 0],
      diagnostic: 'browser store outcome: corrupt',
      rejectTransfer: true,
      oversized: true,
    },
    {
      name: 'finally-home',
      key: wrapper.key,
      space: 3,
      record: [
        wrapper.record[0],
        ...wrapper.record.slice(1, 8),
        255,
        ...wrapper.record.slice(9),
      ],
      diagnostic: 'missing Promise job compartment',
      rejectTransfer: true,
    },
    {
      name: 'finally-owner',
      key: [1, ...wrapper.id],
      record: [4],
      diagnostic: 'missing function record',
      rejectTransfer: true,
    },
    {
      name: 'finally-missing-callback',
      key: captureKey(wrapper.record, 9),
      space: 3,
      record: null,
      diagnostic: 'missing required Promise record',
      rejectTransfer: true,
    },
    {
      name: 'finally-callback-kind',
      key: captureKey(wrapper.record, 9),
      space: 3,
      record: [0],
      diagnostic: 'invalid Promise finally wrapper captures',
      rejectTransfer: true,
    },
    {
      name: 'finally-constructor-kind',
      key: captureKey(wrapper.record, 17),
      space: 3,
      record: [0],
      diagnostic: 'invalid Promise finally wrapper captures',
      rejectTransfer: true,
    },
    {
      name: 'capability-result-kind',
      key: capabilityResult,
      space: 3,
      record: [0],
      diagnostic: 'invalid generic Promise capability result',
      rejectTransfer: true,
    },
    {
      name: 'constructible-disagreement',
      key: resolverMetadata,
      record: [4],
      diagnostic: 'closure metadata disagrees with verified constructor kind',
    },
  ];
  await checkDamagedPoints(image, cases, authorize);
  return cases.length;
}

/** @param {WireTransfer} image @param {number} tag */
function proxyHeader(image, tag) {
  const [header, ...extras] = image.points.filter(
    ([[space, key], value]) => space === 1 && key[0] === 1 && value[0] === tag,
  );
  if (!header || extras.length) {
    throw Error('expected exactly one Proxy or revoker header');
  }
  return header;
}

/** @param {WireTransfer} live @param {WireTransfer} revoked */
function checkProxyGraph(live, revoked) {
  const [[, proxyKey], proxy] = proxyHeader(live, 0x23);
  const [, revoker] = proxyHeader(live, 0x24);
  if (
    proxy.length !== 23 ||
    proxy[1] !== 1 ||
    proxy[2] !== 1 ||
    proxy[3] !== 9 ||
    proxy[4] !== 6 ||
    proxy[13] !== 9 ||
    proxy[14] !== 6 ||
    revoker[1] !== 1 ||
    canonical(revoker.slice(2)) !== canonical(proxyKey.slice(1))
  ) {
    throw Error('live Proxy and revoker did not retain their expected links');
  }
  for (const expected of [
    [0x23, 1, 0],
    [0x24, 0],
  ]) {
    const [tag] = expected;
    const [key, record] = proxyHeader(revoked, tag);
    const [liveKey] = proxyHeader(live, tag);
    if (
      canonical(key) !== canonical(liveKey) ||
      canonical(record) !== canonical(expected)
    ) {
      throw Error('revocation changed identity or retained a cleared link');
    }
  }
}

/** @param {WireTransfer} before */
async function checkProxyPublicationAbort(before) {
  let injected = false;
  let aborted = false;
  let stagedOutputs = false;
  const store = await openIndexedStore({
    name: database,
    vat: 'native-to-browser',
    consumerTransferValidator: module,
    trace(event) {
      if (event.op !== 'publish') return;
      aborted ||= event.access === 'abort';
      stagedOutputs ||=
        event.access === 'add' &&
        event.store === 'batches' &&
        event.bytes === 2;
    },
    testHooks: {
      afterPointPut() {
        if (injected) return false;
        injected = true;
        return true;
      },
    },
  });
  try {
    const observation = await runVm(module, store, {
      command: 'proxyPublicationAbort',
      profile,
    });
    if (
      !injected ||
      !aborted ||
      !stagedOutputs ||
      canonical(observation) !==
        canonical({
          aborted: fixture.control.resume.settle,
          state: fixture.control.seed.state,
        }) ||
      canonical(transferWire(await store.exportCheckpoint('pending'))) !==
        canonical(before)
    ) {
      throw Error(
        'failed publication did not preserve the live Proxy checkpoint',
      );
    }
    return observation;
  } finally {
    store.close();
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
              vat === 'retry' &&
              [
                'patterns',
                'string-iterators',
                'promise-methods',
                'for-in',
                'bound-functions',
                'spread',
                'object-rest-spread',
                'object-methods',
                'exact-math',
                'array-methods',
                'guest-symbols',
                'coalescing',
                'exponentiation',
                'bitwise',
                'boxed-scalars',
                'durable-set',
                'set-composition',
                'native-errors',
                'aggregate-error',
                'generators',
                'promise-combinators',
                'template-literals',
                'uint8array-iteration',
                'base-classes',
                'new-target',
                'derived-classes',
                'reflect-call',
                'arguments-object',
                'public-class-elements',
                'private-class-elements',
                'optional-chains-and-logical-assignment',
                'async-iteration',
                'async-generators',
                'assignment-patterns',
                'large-byte-views',
                'named-async-functions',
                'array-reduction',
                'regexp-properties',
                'string-from-code-point',
                'array-string',
                'bigint-objects',
                'bigint-comparisons',
                'bigint-operators',
                'json',
                'object-descriptors',
              ].includes(profile)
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
        if (
          ['exponentiation', 'bitwise'].includes(profile) &&
          phase === 'resume'
        ) {
          checkUnrelatedPointReads(trace);
        }
        if (profile === 'large-byte-views' && phase === 'resume') {
          const backingReads = trace.filter(
            ({ op, access, store, key }) =>
              op === 'read' &&
              access === 'get' &&
              store === 'points' &&
              Array.isArray(key) &&
              key[1] === 1 &&
              typeof key[2] === 'string' &&
              key[2].startsWith('05'),
          );
          // Index 8,000,000 is observed as zero without a persisted page.
          const expectedPages = new Set([0, 1, 1953, 25_599]);
          if (
            backingReads.length === 0 ||
            backingReads.some(({ key }) => {
              const hex = /** @type {[string, number, string]} */ (key)[2];
              return !expectedPages.has(Number.parseInt(hex.slice(-8), 16));
            })
          ) {
            throw Error(
              'resume accessed a backing page outside the sparse fixture',
            );
          }
        }
        if (phase === 'resume' && vat !== 'immediate' && !delayed) {
          throw Error('fixture missed the cold point read');
        }
        if (
          profile === 'object-rest-spread' &&
          phase === 'resume' &&
          !readExecutionPoint(trace, vat, lateSourceKey)
        ) {
          throw Error('fixture missed the resumed spread source read');
        }
        if (
          profile === 'string-iterators' &&
          phase === 'verify' &&
          trace.some(
            ({ op, key }) =>
              op === 'read' &&
              Array.isArray(key) &&
              key[1] === 1 &&
              typeof key[2] === 'string' &&
              key[2].startsWith('15'),
          )
        ) {
          throw Error('completed String Iterator accessed persisted source');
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
      consumerTransferValidator: module,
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
      if (
        [
          'proxy62',
          'string-iterators',
          'promise-methods',
          'for-in',
          'bound-functions',
          'spread',
          'object-rest-spread',
          'object-methods',
          'exact-math',
          'array-methods',
          'guest-symbols',
          'coalescing',
          'exponentiation',
          'bitwise',
          'boxed-scalars',
          'durable-set',
          'set-composition',
          'native-errors',
          'aggregate-error',
          'generators',
          'promise-combinators',
          'template-literals',
          'uint8array-iteration',
          'base-classes',
          'new-target',
          'derived-classes',
          'reflect-call',
          'arguments-object',
          'public-class-elements',
          'private-class-elements',
          'optional-chains-and-logical-assignment',
          'async-iteration',
          'async-generators',
          'assignment-patterns',
          'large-byte-views',
          'named-async-functions',
          'array-reduction',
          'regexp-properties',
          'string-from-code-point',
          'array-string',
          'bigint-objects',
          'bigint-comparisons',
          'bigint-operators',
          'json',
          'object-descriptors',
        ].includes(profile)
      ) {
        const image = /** @type {WireTransfer} */ (evidence.browserExport);
        if (profile === 'string-iterators') checkStringPoints(image, true);
        else if (profile === 'for-in') checkForInPoints(image);
        else if (profile === 'promise-methods') checkPromisePoints(image);
        else if (profile === 'spread') checkSpreadPoints(image, true);
        else if (profile === 'object-rest-spread')
          checkObjectLiteralPoints(image, true);
        else if (profile === 'large-byte-views')
          checkLargeByteViewsPoints(image, '50');
        if (
          canonical({ ...image, lineage: fixture.nativeExport.lineage }) !==
          canonical(fixture.nativeExport)
        ) {
          throw Error('native and browser seed records differ');
        }
      }
    } finally {
      source.close();
    }
  } else if (phase === 'abort' || phase === 'resume' || phase === 'verify') {
    const target = await openIndexedStore({
      name: database,
      vat: 'native-to-browser',
      consumerTransferValidator: module,
    });
    try {
      if (
        phase ===
        ([
          'proxy62',
          'protected',
          'patterns',
          'string-iterators',
          'promise-methods',
          'for-in',
          'bound-functions',
          'spread',
          'object-rest-spread',
          'object-methods',
          'exact-math',
          'array-methods',
          'guest-symbols',
          'coalescing',
          'exponentiation',
          'bitwise',
          'boxed-scalars',
          'durable-set',
          'set-composition',
          'native-errors',
          'aggregate-error',
          'generators',
          'promise-combinators',
          'template-literals',
          'uint8array-iteration',
          'base-classes',
          'new-target',
          'derived-classes',
          'reflect-call',
          'arguments-object',
          'public-class-elements',
          'private-class-elements',
          'optional-chains-and-logical-assignment',
          'async-iteration',
          'async-generators',
          'assignment-patterns',
          'large-byte-views',
          'named-async-functions',
          'array-reduction',
          'regexp-properties',
          'string-from-code-point',
          'array-string',
          'bigint-objects',
          'bigint-comparisons',
          'bigint-operators',
          'json',
          'object-descriptors',
        ].includes(profile)
          ? 'abort'
          : 'resume')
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
        if (
          [
            'large-byte-views',
            'named-async-functions',
            'array-reduction',
            'regexp-properties',
            'string-from-code-point',
            'array-string',
            'bigint-objects',
            'bigint-comparisons',
            'bigint-operators',
            'json',
            'object-descriptors',
          ].includes(profile)
        ) {
          const unconfigured = await openIndexedStore({
            name: `${database}-unconfigured`,
            vat: 'native-to-browser',
          });
          try {
            const image = decodeTransfer(fixture.nativeExport);
            if (
              (await unconfigured.importCheckpoint(image, () => true))
                .status !== 'failed' ||
              (await unconfigured.request({ id: 0, op: 'open' })).status !==
                'fresh'
            ) {
              throw Error(`${profile} imported without the typed validator`);
            }
          } finally {
            unconfigured.close();
          }
        }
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
        let predecessor =
          profile === 'object-descriptors'
            ? '59'
            : profile === 'bigint-operators'
              ? '58'
              : profile === 'bigint-comparisons'
                ? '57'
                : profile === 'bigint-objects'
                  ? '56'
                  : profile === 'array-string'
                    ? '55'
                    : profile === 'large-byte-views'
                      ? '49'
                      : profile === 'regexp-properties'
                        ? '53'
                        : profile === 'string-from-code-point'
                          ? '54'
                          : undefined;
        if (profile === 'json') predecessor = '60';
        incompatible.head.formatVersion = predecessor ?? '99';
        if (predecessor !== undefined) {
          for (const entry of incompatible.history)
            entry.head.formatVersion = predecessor;
        }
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
        if (profile === 'string-from-code-point') {
          for (const kind of /** @type {const} */ (['saved', 'bound'])) {
            const damaged = structuredClone(
              /** @type {WireTransfer} */ (fixture.nativeExport),
            );
            damageFromCodePointReference(damaged, kind);
            if (
              (
                await target.importCheckpoint(
                  decodeTransfer(damaged),
                  authorize,
                )
              ).status !== 'failed' ||
              (await target.request({ id: 2, op: 'open' })).status !== 'fresh'
            ) {
              throw Error(
                'malformed String.fromCodePoint reference exposed a head',
              );
            }
          }
        }
        if (profile === 'regexp-properties') {
          const damaged = structuredClone(
            /** @type {WireTransfer} */ (fixture.nativeExport),
          );
          damagePropertySource(damaged, 'Dsrt');
          if (
            (await target.importCheckpoint(decodeTransfer(damaged), authorize))
              .status !== 'failed' ||
            (await target.request({ id: 2, op: 'open' })).status !== 'fresh'
          ) {
            throw Error('malformed property source exposed an imported head');
          }
        }
        if (
          [
            'protected',
            'bindings',
            'iterators',
            'binary',
            'map',
            'patterns',
            'string-iterators',
            'promise-methods',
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
          const otherFormat =
            {
              map: '6',
              patterns: '7',
              'string-iterators': '8',
              'promise-methods': '9',
            }[profile] ?? '3';
          ancestor.head.formatVersion = otherFormat;
          const profileMismatch = structuredClone(fixture.nativeExport);
          // Keep the identity and bytes of every artifact valid while changing
          // the checkpoint profile consistently across the entire history.
          profileMismatch.head.formatVersion = otherFormat;
          for (const entry of profileMismatch.history) {
            entry.head.formatVersion = otherFormat;
          }
          let artifactMismatch = profileMismatch;
          if (profile === 'string-iterators') {
            const recordMismatch = await runVm(module, target, {
              command: 'validateTransfer',
              profile,
              transfer: profileMismatch,
            });
            if (
              recordMismatch.valid ||
              !recordMismatch.error.includes('String Iterator metadata')
            ) {
              throw Error(
                'checkpoint format 8 accepted a String Iterator record',
              );
            }
            artifactMismatch = {
              ...profileMismatch,
              points: profileMismatch.points.filter(
                ([[space, key], record]) =>
                  space !== 1 ||
                  (key[0] !== 0x14 &&
                    key[0] !== 0x15 &&
                    !(key[0] === 1 && record[0] === 0x0c)),
              ),
            };
          }
          if (profile === 'promise-methods') {
            const recordMismatch = await runVm(module, target, {
              command: 'validateTransfer',
              profile,
              transfer: profileMismatch,
            });
            if (
              recordMismatch.valid ||
              !recordMismatch.error.includes('constructible closure metadata')
            ) {
              throw Error(
                'checkpoint format 9 accepted constructible closure metadata',
              );
            }
            const wrapperMismatch = {
              ...profileMismatch,
              points: profileMismatch.points.map(([identity, record]) =>
                identity[0] === 1 && identity[1][0] === 1 && record[0] === 0x0e
                  ? [identity, [4]]
                  : [identity, record],
              ),
            };
            const wrapperCheck = await runVm(module, target, {
              command: 'validateTransfer',
              profile,
              transfer: wrapperMismatch,
            });
            if (
              wrapperCheck.valid ||
              !wrapperCheck.error.includes('Promise finally function metadata')
            ) {
              throw Error(
                'checkpoint format 9 accepted native Promise wrapper metadata',
              );
            }
            artifactMismatch = {
              ...wrapperMismatch,
              points: wrapperMismatch.points
                .filter(
                  ([[space, key], record]) =>
                    !(
                      space === 3 &&
                      (begins(key, finallyPrefix) ||
                        (begins(key, capabilityPrefix) && record.length === 25))
                    ),
                )
                .map(([identity, record]) =>
                  identity[0] === 1 &&
                  identity[1][0] === 1 &&
                  record[0] === 0x0d
                    ? [identity, [4]]
                    : [identity, record],
                ),
            };
          }
          if (profile === 'promise-methods') {
            const orphaned = await runVm(module, target, {
              command: 'validateTransfer',
              profile,
              transfer: artifactMismatch,
            });
            if (
              orphaned.valid ||
              !orphaned.error.includes('unknown intrinsic identity')
            ) {
              throw Error(
                'format 9 accepted an orphaned Promise catch capture',
              );
            }
            const points = artifactMismatch.points.filter(
              ([[space, key], record]) =>
                !(
                  space === 3 &&
                  begins(key, promiseValuePrefix) &&
                  begins(record, promiseCatchReference)
                ),
            );
            if (points.length !== artifactMismatch.points.length - 1) {
              throw Error(
                'expected one new native reference in Promise captures',
              );
            }
            artifactMismatch = { ...artifactMismatch, points };
          }
          const mismatchCheck = await runVm(module, target, {
            command: 'validateTransfer',
            profile,
            transfer: artifactMismatch,
          });
          // A profile 6 artifact can fail compatibility during decoding,
          // before the transfer validator compares its decoded profile.
          const artifactRejected =
            mismatchCheck.error?.includes('artifact profile') ||
            (profile === 'binary' &&
              mismatchCheck.error ===
                'Corrupt: invalid transfer artifact: Incompatible');
          if (mismatchCheck.valid || !artifactRejected) {
            throw Error(
              `expected artifact profile rejection: ${JSON.stringify(mismatchCheck)}`,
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
        if (profile === 'string-iterators') {
          evidence.corruptStringPointsRejected =
            await checkMalformedStringCheckpoint(authorize);
        }
        if (profile === 'promise-methods') {
          evidence.corruptPromisePointsRejected =
            await checkMalformedPromiseCheckpoint(authorize);
        }
        if (profile === 'for-in') {
          const image = /** @type {WireTransfer} */ (fixture.nativeExport);
          const damages = forInDamageCases(image);
          for (const damage of damages) {
            const transfer = damageForInImage(image, damage);
            const validation = await runVm(module, target, {
              command: 'validateTransfer',
              profile,
              transfer,
            });
            if (
              validation.valid ||
              !validation.error.includes(damage.importDiagnostic)
            ) {
              throw Error(`browser validation did not reject ${damage.name}`);
            }
            const rejected = await target.importCheckpoint(
              decodeTransfer(transfer),
              authorize,
            );
            if (
              rejected.status !== 'failed' ||
              (await target.request({ id: 0, op: 'open' })).status !== 'fresh'
            ) {
              throw Error(
                `malformed for-in import published a head: ${damage.name}`,
              );
            }
          }
          await checkDamagedPoints(
            image,
            damages.map(damage => ({
              ...damage,
              space: 3,
              rejectTransfer: true,
            })),
            authorize,
          );
          evidence.corruptForInPointsRejected = damages.length;
        }
        if (profile === 'object-rest-spread') {
          const image = /** @type {WireTransfer} */ (fixture.nativeExport);
          const substitution = checkObjectLiteralPoints(image, true);
          if (!substitution) throw Error('expected one private literal target');
          await checkDamagedPoints(
            image,
            [
              {
                name: 'object-literal-target',
                space: 3,
                ...substitution,
                diagnostic: 'invalid continuation object literal slot',
                rejectTransfer: true,
                unreadKey: lateSourceKey,
              },
            ],
            authorize,
          );
          evidence.objectLiteralSubstitutionRejected = true;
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
        if (profile === 'proxy62') {
          evidence.publicationAbort = await checkProxyPublicationAbort(before);
        }
        const prefix =
          profile === 'patterns'
            ? patternPrefix
            : [
                  'coalescing',
                  'exponentiation',
                  'bitwise',
                  'boxed-scalars',
                  'durable-set',
                  'set-composition',
                  'native-errors',
                  'aggregate-error',
                  'generators',
                  'promise-combinators',
                  'template-literals',
                  'uint8array-iteration',
                  'base-classes',
                  'new-target',
                  'derived-classes',
                  'reflect-call',
                  'arguments-object',
                  'public-class-elements',
                  'private-class-elements',
                  'optional-chains-and-logical-assignment',
                  'async-iteration',
                  'assignment-patterns',
                ].includes(profile)
              ? framePrefix
              : profile === 'async-generators'
                ? asyncGeneratorFramePrefix
                : pendingPrefix;
        const pending = before.points.filter(
          ([point]) =>
            point[0] === 3 &&
            prefix.every((byte, index) => point[1][index] === byte),
        );
        const expectedPending = {
          patterns: 8,
          protected: 2,
          coalescing: 4,
          exponentiation: 6,
          bitwise: 6,
          'boxed-scalars': 1,
          'durable-set': 1,
          'set-composition': 1,
          'native-errors': 1,
          'aggregate-error': 1,
          generators: 1,
          'promise-combinators': 1,
          'template-literals': 1,
          'uint8array-iteration': 1,
          'base-classes': 1,
          'new-target': 1,
          'derived-classes': 1,
          'reflect-call': 1,
          'arguments-object': 1,
          'public-class-elements': 1,
          'private-class-elements': 1,
          'optional-chains-and-logical-assignment': 1,
          'async-iteration': 1,
          'async-generators': 1,
          'assignment-patterns': 1,
        }[profile];
        if (
          expectedPending !== undefined &&
          pending.length !== expectedPending
        ) {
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
        const retryTransfer =
          [
            'proxy62',
            'for-in',
            'bound-functions',
            'spread',
            'object-rest-spread',
            'object-methods',
            'exact-math',
            'array-methods',
            'guest-symbols',
            'coalescing',
            'exponentiation',
            'bitwise',
            'boxed-scalars',
            'durable-set',
            'set-composition',
            'native-errors',
            'aggregate-error',
            'generators',
            'promise-combinators',
            'template-literals',
            'uint8array-iteration',
            'base-classes',
            'new-target',
            'derived-classes',
            'reflect-call',
            'arguments-object',
            'public-class-elements',
            'private-class-elements',
            'optional-chains-and-logical-assignment',
            'async-iteration',
            'async-generators',
            'assignment-patterns',
            'large-byte-views',
            'named-async-functions',
            'array-reduction',
            'regexp-properties',
            'string-from-code-point',
            'array-string',
            'bigint-objects',
            'bigint-comparisons',
            'bigint-operators',
            'json',
            'object-descriptors',
          ].includes(profile) && phase === 'resume';
        const observation = await runVm(module, target, {
          command: phase,
          profile,
          shortBudget: retryTransfer
            ? fixture.retry.resume.exhausted.initial
            : undefined,
        });
        const expected = (retryTransfer ? fixture.retry : fixture.control)[
          phase
        ];
        if (canonical(observation) !== canonical(expected)) {
          throw Error(
            'native-to-browser transfer did not preserve resume parity',
          );
        }
        if (profile === 'proxy62' && phase === 'resume') {
          const revoked = transferWire(
            await target.exportCheckpoint('settled'),
          );
          checkProxyGraph(fixture.nativeExport, revoked);
          evidence.revokedExport = revoked;
          evidence.proxySlotsCleared = true;
        }
        if (profile === 'string-iterators' && phase === 'resume') {
          checkStringPoints(
            transferWire(await target.exportCheckpoint('settled')),
            false,
          );
          evidence.stringSourceChunksRetired = true;
        }
        if (profile === 'for-in' && phase === 'resume') {
          const settled = transferWire(
            await target.exportCheckpoint('settled'),
          );
          for (const family of /** @type {const} */ ([
            'slot',
            'cursor',
            'snapshot',
            'seen',
            'visit',
            'frame',
          ])) {
            if (forInPoints(settled, family).length !== 0) {
              throw Error(
                `settled checkpoint retained for-in ${family} records`,
              );
            }
          }
          evidence.forInPointsRetired = true;
        }
        if (profile === 'spread' && phase === 'resume') {
          checkSpreadPoints(
            transferWire(await target.exportCheckpoint('settled')),
            false,
          );
          evidence.spreadPointsRetired = true;
        }
        if (profile === 'object-rest-spread' && phase === 'resume') {
          checkObjectLiteralPoints(
            transferWire(await target.exportCheckpoint('settled')),
            false,
          );
          evidence.objectLiteralPointsRetired = true;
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
