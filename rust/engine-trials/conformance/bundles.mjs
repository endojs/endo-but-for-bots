// @ts-check
import { createHash } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const [rootPath, outPath] = process.argv.slice(2);
if (!rootPath || !outPath) throw Error('usage: bundles.mjs ENDO_ROOT OUT_DIR');

const root = pathToFileURL(`${resolve(rootPath)}/`);
await import(new URL('packages/init/index.js', root).href);
const { default: bundleSource } = await import(
  new URL('packages/bundle-source/src/index.js', root).href
);
const out = resolve(outPath);
await mkdir(out, { recursive: true });

const workloads = [
  [
    'meaning',
    'packages/bundle-source/demo/meaning.js',
    'meaning',
    `
    if (app.meaning !== 42) throw RangeError("meaning");
  `,
  ],
  [
    'base64',
    'packages/base64/index.js',
    'encodeBase64',
    `
    const inputs = new Uint8Array([102, 111, 111, 98, 97, 114]);
    const encoded = app.encodeBase64(inputs);
    if (encoded !== "Zm9vYmFy") throw RangeError("encode");
    const decoded = app.decodeBase64(encoded);
    if (decoded.length !== inputs.length) throw RangeError("length");
    for (let i = 0; i < inputs.length; i += 1) {
      if (decoded[i] !== inputs[i]) throw RangeError("decode");
    }
  `,
  ],
  [
    'cache-map',
    'packages/cache-map/index.js',
    'makeCacheMapKit',
    `
    const { cache } = app.makeCacheMapKit(2, { makeMap: Map });
    cache.set("a", 1);
    cache.set("b", 2);
    if (cache.get("a") !== 1) throw RangeError("first hit");
    cache.set("c", 3);
    if (cache.has("b") || cache.get("a") !== 1 || cache.get("c") !== 3) {
      throw RangeError("eviction order");
    }
  `,
  ],
  [
    'counter',
    'packages/demo/counter.js',
    'make',
    `
    const counter = app.make();
    if (counter.incr() !== 1 || counter.incr() !== 2) throw RangeError("incr");
  `,
  ],
];

for (const [name, filename, binding, invoke] of workloads) {
  for (const format of /** @type {const} */ (['endoScript', 'getExport'])) {
    const bundlerInput = new URL(filename, root);
    const { source } = await bundleSource(bundlerInput.pathname, {
      format,
      elideComments: true,
    });

    // Preserve the generated expression, with the same invocation used by
    // importBundle for these formats, and append a checked workload.
    const stem = `${name}.${format}`;
    const original = source.trimEnd();
    const optionalTerminator = original.endsWith(';') ? '' : ';';
    const appended =
      format === 'getExport'
        ? `const getExport = ${original}${optionalTerminator}\nconst app = getExport();\n`
        : `const app = ${original}${optionalTerminator}\n`;
    const init = `"use strict";\n${appended}\nif (!("${binding}" in app)) throw TypeError("missing export");\n`;
    const task = `${init}${invoke}\n"ok";\n`;
    const compartment = new Compartment({
      assert: globalThis.assert,
      HandledPromise: globalThis.HandledPromise,
    });
    const oracle = compartment.evaluate(task);
    if (oracle !== 'ok') throw Error(`wrong Node/SES completion for ${stem}`);
    await writeFile(resolve(out, `${stem}.source.js`), source);
    await writeFile(resolve(out, `${stem}.init.js`), init);
    await writeFile(resolve(out, `${stem}.invoke.js`), task);
    const sha256 = createHash('sha256').update(source).digest('hex');
    console.log(
      JSON.stringify({
        stem,
        filename,
        sourceBytes: Buffer.byteLength(source),
        inputBytes: Buffer.byteLength(task),
        sha256,
        oracle,
      }),
    );
  }
}
