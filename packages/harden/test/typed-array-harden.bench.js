// Benchmark: `harden` of large TypedArrays, purely indexed (the fast path of
// designs/hardener-indexed-cardinality.md) and carrying one expando (the
// generic path, which must not regress).
//
// Run from `packages/harden/`:
//   node test/typed-array-harden.bench.js
//   node test/typed-array-harden.bench.js /path/to/other/make-hardener.js
//
// The second form loads another copy of the hardener (for instance the one on
// the base branch, from a separate worktree) so the two can be compared on
// one machine. Each sample hardens a fresh view with a fresh hardener; the
// median of the samples is reported. The fast path still materializes
// `Reflect.ownKeys` once (O(n)); what it removes is the per-key descriptor
// reads and the second descriptor enumeration, so the result is a
// constant-factor change, not an asymptotic one.

import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';
import { argv, hrtime } from 'node:process';

const target = argv[2]
  ? pathToFileURL(resolve(argv[2])).href
  : new URL('../make-hardener.js', import.meta.url).href;
const { makeHardener } = await import(target);

const SIZES = [16 * 1024, 64 * 1024, 256 * 1024, 1024 * 1024];
const SAMPLES = 15;

const nowNs = () => Number(hrtime.bigint());

// A prototype that does not lead to the realm's intrinsics, so that each
// sample hardens the view alone.
const isolated = () => ({ __proto__: null });

const makeView = (n, expando) => {
  const view = new Uint8Array(n);
  Object.setPrototypeOf(view, isolated());
  if (expando) {
    Object.defineProperty(view, 'x', {
      value: 1,
      writable: true,
      enumerable: true,
      configurable: true,
    });
  }
  return view;
};

const median = values => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
};

const measure = (n, expando) => {
  const samples = [];
  for (let i = 0; i < SAMPLES; i += 1) {
    const view = makeView(n, expando);
    const harden = makeHardener({ traversePrototypes: true });
    const start = nowNs();
    harden(view);
    samples.push(nowNs() - start);
  }
  return median(samples) / 1e6;
};

console.log(`hardener: ${target}`);
console.log('bytes\tpure ms\tone-expando ms');
for (const n of SIZES) {
  // Warm up both paths at this size first.
  measure(n, false);
  measure(n, true);
  console.log(
    `${n}\t${measure(n, false).toFixed(3)}\t${measure(n, true).toFixed(3)}`,
  );
}
