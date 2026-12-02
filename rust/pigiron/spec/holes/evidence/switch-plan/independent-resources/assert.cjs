const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const build = process.argv[2];
const variants = ['baseline', 'S12', 'S13', 'S14', 'S15', 'S16', 'S43'];
const modules = Object.fromEntries(variants.map(variant => [
  variant,
  new WebAssembly.Module(fs.readFileSync(path.join(build, `${variant}.wasm`))),
]));
const initial = 18;

function measure(variant, maximum, count, defaults, padding) {
  const module = modules[variant];
  const exports = WebAssembly.Module.exports(module)
    .filter(entry => entry.kind === 'function' && entry.name.endsWith('resource_probe'));
  assert.equal(exports.length, 1);
  const memory = new WebAssembly.Memory({ initial, maximum });
  const instance = new WebAssembly.Instance(module, { env: { memory } });
  let result;
  try {
    result = instance.exports[exports[0].name](count, defaults, padding);
  } catch (error) {
    assert(error instanceof WebAssembly.RuntimeError);
    // Verify allocator provenance so unrelated traps cannot count as kills.
    assert.match(error.stack, /alloc_error_handler/);
    return 'allocation trap';
  }
  const outcome = ['success', 'Capacity', 'DuplicateDefault(1)'][result];
  assert(outcome, `Invalid probe result ${result} for ${variant}`);
  return outcome;
}

for (const [variant, maximum, count, defaults, padding, baseline, mutant] of [
  ['S12', 19, 2614, 1, 72, 'success', 'Capacity'],
  ['S13', 20, 65536, 0, 0, 'Capacity', 'allocation trap'],
  ['S14', 20, 65536, 2, 0, 'DuplicateDefault(1)', 'Capacity'],
  ['S15', 70, 131072, 0, 0, 'success', 'allocation trap'],
  ['S16', 45, 65536, 0, 0, 'success', 'allocation trap'],
  ['S43', 18, 0, 0, 0, 'Capacity', 'allocation trap'],
]) {
  assert.equal(measure('baseline', maximum, count, defaults, padding), baseline, variant);
  assert.equal(measure(variant, maximum, count, defaults, padding), mutant, variant);
  const uncappedOutcome = defaults === 2 ? 'DuplicateDefault(1)' : 'success';
  assert.equal(measure('baseline', 256, count, defaults, padding), uncappedOutcome, variant);
  assert.equal(measure(variant, 256, count, defaults, padding), uncappedOutcome, variant);
  console.log(`${variant} with ${maximum} pages, ${count} clauses, ${defaults} defaults and ${padding} padding bytes: ${baseline} → ${mutant}; at 256 pages both return ${uncappedOutcome}`);
}
