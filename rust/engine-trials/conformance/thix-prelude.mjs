// @ts-check
import { resolve } from 'node:path';
import { readFile, writeFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';

const [hostPath, guestPath, outPath] = process.argv.slice(2);
if (!hostPath || !guestPath || !outPath) {
  throw Error('usage: thix-prelude.mjs HOST_ROOT GUEST_BUNDLES OUT_DIR');
}
const root = pathToFileURL(`${resolve(hostPath)}/`);
await import(new URL('packages/init/index.js', root).href);
const { bundleScript } = await import(
  new URL('packages/bundle-source/src/script.js', root).href
);
const preludeEntry = new URL('packages/thixotrope/src/guest/prelude.js', root);
const { guestPrelude } = await import(preludeEntry.href);
const { source } = await bundleScript(preludeEntry.pathname, 'endoScript', {
  elideComments: true,
});
const preludeSource = source.trimEnd().replace(/;$/u, '');
await writeFile(
  resolve(outPath, 'guest-prelude.js'),
  `globalThis.__trialPrelude = (${preludeSource}).guestPrelude;\n`,
);

const checks = {
  exec: [
    'makeExecScope',
    'typeof namespace.makeExecScope().run === "function"',
  ],
  factory: ['make', 'true'],
  session: [
    'makeSpareMaker',
    'typeof namespace.makeSpareMaker().make === "function"',
  ],
};
for (const [name, [exportName, behavior]] of Object.entries(checks)) {
  const code = await readFile(resolve(guestPath, `${name}.js`), 'utf8');
  const compartment = new Compartment();
  Object.assign(compartment.globalThis, guestPrelude);
  const namespace = compartment.evaluate(code);
  if (typeof namespace[exportName] !== 'function') {
    throw TypeError(`missing Node/SES export: ${exportName}`);
  }
  if (
    name === 'session' &&
    typeof namespace.makeSpareMaker().make !== 'function'
  ) {
    throw TypeError('unexpected Node/SES session result');
  }
  if (name === 'exec' && typeof namespace.makeExecScope().run !== 'function') {
    throw TypeError('unexpected Node/SES exec result');
  }
  const launch = `"use strict";
const c = new Compartment();
if (typeof __trialPrelude.M.string !== "function") throw TypeError("prelude");
Object.assign(c.globalThis, __trialPrelude);
const namespace = c.evaluate(${JSON.stringify(code)});
if (typeof namespace.${exportName} !== "function") throw TypeError("missing export");
if (!(${behavior})) throw TypeError("unexpected application result");
"ok";
`;
  await writeFile(resolve(outPath, `${name}.launch.js`), launch);
}
