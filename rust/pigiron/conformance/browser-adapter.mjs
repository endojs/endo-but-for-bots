#!/usr/bin/env node
// @ts-check

import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

/** @param {string} wasmBase64 @param {string} inputBase64 */
async function inBrowser(wasmBase64, inputBase64) {
  /** @param {string} base64 */
  const decode = base64 =>
    Uint8Array.from(atob(base64), char => char.charCodeAt(0));
  const input = decode(inputBase64);
  const output = new TextDecoder('utf-8', { fatal: true });
  let outputText = '';
  let inputOffset = 0;
  /** @type {WebAssembly.Memory} */
  let memory;
  const success = 0;
  const badFileDescriptor = 8;
  const exit = Symbol('proc_exit');
  let exitCode = 0;
  /** @param {number} addr @param {number} value */
  const writeSize = (addr, value) =>
    new DataView(memory.buffer).setUint32(addr, value, true);

  const wasi = {
    /** @param {number} fd @param {number} vectors @param {number} count @param {number} result */
    fd_read(fd, vectors, count, result) {
      if (fd !== 0) return badFileDescriptor;
      const start = inputOffset;
      const view = new DataView(memory.buffer);
      for (let i = 0; i < count; i += 1) {
        const pointer = view.getUint32(vectors + 8 * i, true);
        const length = view.getUint32(vectors + 8 * i + 4, true);
        const chunk = input.subarray(inputOffset, inputOffset + length);
        new Uint8Array(memory.buffer, pointer, length).set(chunk);
        inputOffset += chunk.length;
        if (chunk.length < length) break;
      }
      writeSize(result, inputOffset - start);
      return success;
    },
    /** @param {number} fd @param {number} vectors @param {number} count @param {number} result */
    fd_write(fd, vectors, count, result) {
      if (fd !== 1) return badFileDescriptor;
      let written = 0;
      const view = new DataView(memory.buffer);
      for (let i = 0; i < count; i += 1) {
        const pointer = view.getUint32(vectors + 8 * i, true);
        const length = view.getUint32(vectors + 8 * i + 4, true);
        outputText += output.decode(
          new Uint8Array(memory.buffer, pointer, length),
          {
            stream: true,
          },
        );
        written += length;
      }
      writeSize(result, written);
      return success;
    },
    environ_get() {
      return success;
    },
    /** @param {number} count @param {number} bytes */
    environ_sizes_get(count, bytes) {
      writeSize(count, 0);
      writeSize(bytes, 0);
      return success;
    },
    /** @param {number} code */
    proc_exit(code) {
      exitCode = code;
      throw exit;
    },
  };

  try {
    const { instance } = await WebAssembly.instantiate(decode(wasmBase64), {
      wasi_snapshot_preview1: wasi,
    });
    const { memory: linearMemory, _start: start } = instance.exports;
    if (
      !(linearMemory instanceof WebAssembly.Memory) ||
      typeof start !== 'function'
    ) {
      throw Error('Expected a WASI command module with exported memory');
    }
    memory = linearMemory;
    try {
      start();
    } catch (error) {
      if (error !== exit) throw error;
    }
    if (exitCode !== 0)
      throw Error(`WASI command exited with status ${exitCode}`);
    outputText += output.decode();
    const reply = JSON.parse(outputText);
    if (!reply || typeof reply !== 'object' || Array.isArray(reply)) {
      throw Error('WASI command did not return a JSON object');
    }
    outputText = JSON.stringify({
      ...reply,
      browserUserAgent: navigator.userAgent,
    });
  } catch (error) {
    outputText = JSON.stringify({
      status: 'harness-error',
      detail: String(error),
      browserUserAgent: navigator.userAgent,
    });
  }

  // The DOM is the transport to the adapter. Hex avoids HTML entity decoding.
  const result = document.querySelector('#result');
  if (!result) throw Error('Missing browser reply element');
  result.textContent = Array.from(new TextEncoder().encode(outputText), value =>
    value.toString(16).padStart(2, '0'),
  ).join('');
}

const main = () => {
  const [chrome, wasm] = process.argv.slice(2);
  if (!chrome || !wasm) {
    throw Error(
      'Usage: browser-adapter.mjs CHROME_EXECUTABLE PIGIRON_WASI_MODULE',
    );
  }
  const wasmBase64 = readFileSync(wasm).toString('base64');
  const inputBase64 = readFileSync(0).toString('base64');
  const directory = mkdtempSync(join(tmpdir(), 'pigiron-test262-'));
  try {
    const html = join(directory, 'test262.html');
    writeFileSync(
      html,
      '<!doctype html><meta charset="utf-8"><pre id="result"></pre><script src="case.js"></script>',
    );
    // Keep Wasm bytes outside the HTML so dump-dom only returns the reply.
    writeFileSync(
      join(directory, 'case.js'),
      `(${inBrowser.toString()})("${wasmBase64}","${inputBase64}");`,
    );
    const browser = spawnSync(
      chrome,
      [
        '--headless=new',
        '--no-first-run',
        '--no-default-browser-check',
        '--disable-background-networking',
        '--disable-component-update',
        '--disable-sync',
        '--disable-extensions',
        `--user-data-dir=${join(directory, 'profile')}`,
        // Allow asynchronous Wasm initialization before taking the DOM snapshot.
        '--virtual-time-budget=10000',
        '--dump-dom',
        pathToFileURL(html).href,
      ],
      { encoding: 'utf8', timeout: 15_000, killSignal: 'SIGKILL' },
    );
    if (browser.error || browser.status !== 0) {
      throw Error(
        browser.error?.message || browser.stderr.trim() || 'Chrome failed',
      );
    }
    const result = /<pre id="result">([0-9a-f]+)<\/pre>/u.exec(browser.stdout);
    if (!result || result[1].length % 2 !== 0) {
      throw Error('Chrome did not return the WASI command reply');
    }
    process.stdout.write(
      new TextDecoder('utf-8', { fatal: true }).decode(
        Uint8Array.from(result[1].match(/../gu) ?? [], byte =>
          Number.parseInt(byte, 16),
        ),
      ),
    );
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
};

try {
  main();
} catch (error) {
  console.log(
    JSON.stringify({ status: 'harness-error', detail: String(error) }),
  );
}
