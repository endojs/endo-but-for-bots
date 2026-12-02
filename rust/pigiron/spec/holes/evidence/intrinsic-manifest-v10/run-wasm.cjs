const { readFileSync } = require('node:fs');
const { WASI } = require('node:wasi');

const wasi = new WASI({ version: 'preview1' });
const imports = wasi.getImportObject();
for (const name of ['clock_res_get', 'clock_time_get', 'random_get']) {
    imports.wasi_snapshot_preview1[name] = () => {
        throw new Error(`INTRINSIC-V10-GLOBALS-1: Wasm metadata invoked ${name}`);
    };
}
const moduleBytes = new WebAssembly.Module(readFileSync(process.argv[2]));
wasi.start(new WebAssembly.Instance(moduleBytes, imports));
