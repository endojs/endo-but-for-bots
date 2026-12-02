// @ts-check

import { readFile } from 'node:fs/promises';

import harden from '../../../packages/harden/index.js';

// Serve only the browser entry of @endo/harden and its static dependencies.
const hardenFiles = harden([
  'index.js',
  'make-hardener.js',
  'make-selector.js',
]);

/** @param {string[]} fixtureFiles */
export const loadFixtureModules = async fixtureFiles => {
  const entries = [
    ...fixtureFiles.map(file => [`/${file}`, file]),
    ...hardenFiles.map(file => [
      `/packages/harden/${file}`,
      `../../../packages/harden/${file}`,
    ]),
  ];
  return new Map(
    await Promise.all(
      entries.map(
        async ([route, file]) =>
          /** @type {const} */ ([
            route,
            await readFile(new URL(file, import.meta.url)),
          ]),
      ),
    ),
  );
};
harden(loadFixtureModules);
