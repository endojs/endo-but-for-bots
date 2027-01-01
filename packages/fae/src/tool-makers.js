// @ts-check
// spell-out-exempt: preserve existing public dirPath and makeListDirTool names.
/* global setTimeout */

import fs from 'fs';
import path from 'path';

import { E } from '@endo/eventual-send';
import { applyEdits, normalizeEdits } from '@endo/agentry/edit-text';
import { defaultDeniedSegments } from '@endo/daemon/src/mount.js';
import {
  makeSearch,
  GLOB_MAX_RESULTS,
  GREP_MAX_RESULTS,
} from '@endo/platform/fs/search';
import { makeNodeSearchPowers } from '@endo/platform/fs/node/search';
import safeRegex from 'safe-regex2';

import { assertToolArguments } from './tool-arguments.js';

export {
  makeDescribeCapabilityTool,
  makeReadSourcesTool,
} from './source-tools.js';
export { makeViewImageTool } from './image-tool.js';
export { assertToolArguments } from './tool-arguments.js';

/** @import { GrepMatch } from '@endo/platform/fs/search.types.js' */

/**
 * @typedef {object} ToolFunction
 * @property {string} name
 * @property {string} description
 * @property {object} parameters
 */

/**
 * @typedef {object} ToolSchema
 * @property {'function'} type
 * @property {ToolFunction} function
 */

/**
 * @typedef {object} FaeTool
 * @property {() => ToolSchema} schema
 * @property {(args: Record<string, unknown>) => Promise<string>} execute
 * @property {() => string} help
 */

/**
 * Resolve a relative path against the working directory and ensure it
 * does not escape above cwd.
 *
 * @param {string} relativePath
 * @param {string} cwd
 * @returns {string}
 */
const resolveSafe = (relativePath, cwd) => {
  const root = path.resolve(cwd);
  const resolved = path.resolve(root, relativePath);
  const rootPrefix = root.endsWith(path.sep) ? root : `${root}${path.sep}`;
  if (resolved !== root && !resolved.startsWith(rootPrefix)) {
    throw new Error(`Path traversal not allowed: ${relativePath}`);
  }
  return resolved;
};

/**
 * BigInt has no JSON representation, so a result that merely *contains* one
 * throws inside `JSON.stringify` and the whole result is lost — even though
 * the capabilities most worth calling return them (`stat()` sizes and times, a
 * workflow's `status()` and `journal()`). Callers worked around that by
 * hand-rolling this replacer at every call site, which buries the real result
 * in a re-parsed blob. Decimal strings rather than a marshalling sentinel: a
 * tool result is text a model reads, and `"1786825186213908033"` is the
 * readable answer.
 *
 * @param {string} _key
 * @param {unknown} value
 */
const bigintsAsDecimalStrings = (_key, value) =>
  typeof value === 'bigint' ? value.toString() : value;

/**
 * Render a tool result value as text for the model. Plain JSON-serializable
 * values stringify directly. A CapTP presence (a remote capability) has no
 * enumerable own properties, so `JSON.stringify` collapses it to `"{}"` — the
 * model then sees an empty object and can't tell it received a callable
 * capability. When the value answers CapTP introspection, describe it by its
 * remote method names instead so the model knows what it can call (via the
 * exec tool with `E(ref).method()`).
 *
 * @param {unknown} result
 * @returns {Promise<string>}
 */
const renderToolResult = async result => {
  let json;
  try {
    json = JSON.stringify(result, bigintsAsDecimalStrings, 2);
  } catch {
    json = undefined;
  }
  if (json !== undefined && json !== '{}') {
    return json;
  }
  try {
    // `__getMethodNames__` is the CapTP introspection method; it isn't on the
    // typed `E` surface, so reach it through an `any` cast.
    // eslint-disable-next-line no-underscore-dangle
    const methods = await E(/** @type {any} */ (result)).__getMethodNames__();
    if (Array.isArray(methods)) {
      return `[remote capability] callable methods: ${JSON.stringify(methods)}`;
    }
  } catch {
    // Not an introspectable presence; fall through to the best-effort string.
  }
  return json !== undefined ? json : String(result);
};

/**
 * @param {import('@endo/eventual-send').ERef<object>} host
 * @returns {FaeTool}
 */
export const makeEvaluateTool = host => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'evaluate',
      description:
        'Evaluate JavaScript source code in an isolated Endo daemon worker. ' +
        'The code runs in a SES Compartment with E(), M, and makeExo as globals. ' +
        'Use endowments to pass named capabilities from the petname store into scope. ' +
        'Use resultName to store the result under a petname for later lookup.',
      parameters: {
        type: 'object',
        properties: {
          source: {
            type: 'string',
            description: 'JavaScript source code to evaluate.',
          },
          endowments: {
            type: 'object',
            description:
              'Map of variable names to petnames. Each key becomes a variable ' +
              'in the evaluated code, bound to the capability stored under the petname value. ' +
              'Example: { "counter": "my-counter" } makes the capability named "my-counter" ' +
              'available as the variable `counter` in the source code.',
            additionalProperties: { type: 'string' },
          },
          resultName: {
            type: 'string',
            description:
              'Petname to store the evaluation result under. ' +
              'If provided, the result can be retrieved later via lookup.',
          },
          workerName: {
            type: 'string',
            description:
              'Name of the worker to evaluate in. Defaults to "@main". ' +
              'Use provideWorker first if you need a separate worker.',
          },
        },
        required: ['source'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const {
        source,
        endowments = {},
        resultName,
        workerName = '@main',
      } = /** @type {{ source: string, endowments?: Record<string, string>, resultName?: string, workerName?: string }} */ (
        args
      );
      if (!source) {
        throw new Error('source is required');
      }
      const codeNames = Object.keys(
        /** @type {Record<string, string>} */ (endowments),
      );
      const petNames = Object.values(
        /** @type {Record<string, string>} */ (endowments),
      );
      const resultPath = resultName ? [resultName] : undefined;
      const result = await E(host).evaluate(
        workerName,
        source,
        codeNames,
        petNames,
        resultPath,
      );
      if (result === undefined) {
        return 'undefined';
      }
      return renderToolResult(result);
    },
    help() {
      return 'Evaluate JavaScript source code in an isolated Endo daemon worker.';
    },
  });
};
harden(makeEvaluateTool);

/**
 * @param {string} cwd
 * @returns {FaeTool}
 */
export const makeReadFileTool = cwd => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'readFile',
      description:
        'Read the contents of a file. Path is relative to the working directory.',
      parameters: {
        type: 'object',
        properties: {
          filePath: {
            type: 'string',
            description: 'Relative path to the file to read.',
          },
        },
        required: ['filePath'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { filePath } = /** @type {{ filePath: string }} */ (args);
      if (!filePath) {
        throw new Error('filePath is required');
      }
      const resolved = resolveSafe(filePath, cwd);
      const content = await fs.promises.readFile(resolved, 'utf-8');
      if (content.length > 50_000) {
        return `${content.slice(0, 50_000)}\n\n... (truncated, ${content.length} chars total)`;
      }
      return content;
    },
    help() {
      return 'Read the contents of a file relative to the working directory.';
    },
  });
};
harden(makeReadFileTool);

/**
 * @param {string} cwd
 * @returns {FaeTool}
 */
export const makeWriteFileTool = cwd => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'writeFile',
      description:
        'Write contents to a file, creating it if it does not exist. ' +
        'Path is relative to the working directory.',
      parameters: {
        type: 'object',
        properties: {
          filePath: {
            type: 'string',
            description: 'Relative path to the file to write.',
          },
          contents: {
            type: 'string',
            description: 'The full contents to write to the file.',
          },
        },
        required: ['filePath', 'contents'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { filePath, contents } =
        /** @type {{ filePath: string, contents: string }} */ (args);
      if (!filePath || contents === undefined) {
        throw new Error('filePath and contents are required');
      }
      const resolved = resolveSafe(filePath, cwd);
      const dir = path.dirname(resolved);
      await fs.promises.mkdir(dir, { recursive: true });
      await fs.promises.writeFile(resolved, contents, 'utf-8');
      return `Wrote ${contents.length} chars to ${filePath}`;
    },
    help() {
      return 'Write contents to a file, creating it if it does not exist.';
    },
  });
};
harden(makeWriteFileTool);

/**
 * Edit a file by exact-string replacement, modeled on Pi's edit tool. Accepts
 * a single `oldText`/`newText` pair or an `edits` array for batching. Each
 * `oldText` must match exactly once; line endings and a leading BOM are
 * preserved. The replacement algorithm is shared with the Lal agent through
 * `@endo/agentry/edit-text`.
 *
 * @param {string} cwd
 * @returns {FaeTool}
 */
export const makeEditTool = cwd => {
  const editShape = {
    type: 'object',
    properties: {
      oldText: {
        type: 'string',
        description:
          'Exact text to replace. Must occur exactly once in the file; ' +
          'add surrounding context if it is otherwise ambiguous.',
      },
      newText: {
        type: 'string',
        description: 'Replacement text.',
      },
    },
    required: ['oldText', 'newText'],
  };
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'edit',
      description:
        'Edit a file by replacing exact text. Provide a single oldText/newText ' +
        'pair, or an "edits" array to apply several replacements in one call. ' +
        'Each oldText must match exactly once. Path is relative to the working ' +
        'directory.',
      parameters: {
        type: 'object',
        properties: {
          filePath: {
            type: 'string',
            description: 'Relative path to the file to edit.',
          },
          oldText: editShape.properties.oldText,
          newText: editShape.properties.newText,
          edits: {
            type: 'array',
            description:
              'Optional batch of edits; each targets a non-overlapping, ' +
              'uniquely-matching region of the file.',
            items: editShape,
          },
        },
        required: ['filePath'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { filePath } = /** @type {{ filePath: string }} */ (args);
      if (!filePath) {
        throw new Error('filePath is required');
      }
      const edits = normalizeEdits(
        /** @type {{ oldText?: string, newText?: string, edits?: any[] }} */ (
          args
        ),
      );
      const resolved = resolveSafe(filePath, cwd);
      const content = await fs.promises.readFile(resolved, 'utf-8');
      const {
        content: updated,
        diff,
        applied,
      } = applyEdits(content, edits, {
        fileName: filePath,
      });
      await fs.promises.writeFile(resolved, updated, 'utf-8');
      const summary = `Applied ${applied} edit${applied === 1 ? '' : 's'} to ${filePath}`;
      return diff ? `${summary}\n\n${diff}` : summary;
    },
    help() {
      return 'Edit a file by exact-text replacement (single or batched); returns a unified diff.';
    },
  });
};
harden(makeEditTool);

/**
 * @param {string} cwd
 * @returns {FaeTool}
 */
export const makeListDirTool = cwd => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'listDir',
      description:
        'List the contents of a directory. Path is relative to the working directory. ' +
        'Omit path to list the working directory itself.',
      parameters: {
        type: 'object',
        properties: {
          dirPath: {
            type: 'string',
            description:
              'Relative path to the directory. Defaults to "." (working directory).',
          },
        },
        required: [],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { dirPath = '.' } = /** @type {{ dirPath?: string }} */ (args);
      const resolved = resolveSafe(dirPath, cwd);
      const entries = await fs.promises.readdir(resolved, {
        withFileTypes: true,
      });
      const lines = entries.map(e => {
        const suffix = e.isDirectory() ? '/' : '';
        return `${e.name}${suffix}`;
      });
      return lines.join('\n');
    },
    help() {
      return 'List the contents of a directory relative to the working directory.';
    },
  });
};
harden(makeListDirTool);

// The platform search engine (`@endo/platform/fs/search`) over `node:fs`
// powers. Pure over ambient `node:fs`; one instance serves every tool.
const search = makeSearch(makeNodeSearchPowers());

const GREP_MAX_MATCH_CHARACTERS = 1000;

/**
 * Resolve the working directory to its symlink-free physical path and the
 * requested subdirectory within it. The engine confines by *resolved* paths
 * (a symlink pointing outside the root is excluded), so the confinement root
 * must itself be physical — a symlinked cwd (`/tmp` on macOS) would otherwise
 * exclude everything.
 *
 * @param {string} cwd
 * @param {string} dirPath
 * @returns {Promise<{ root: string, confinementRoot: string }>}
 */
const resolveSearchRoot = async (cwd, dirPath) => {
  const confinementRoot = await fs.promises.realpath(cwd);
  const root = resolveSafe(dirPath, confinementRoot);
  const rootStat = await fs.promises.stat(root);
  if (!rootStat.isDirectory()) {
    throw new Error(`Search root is not a directory: ${dirPath}`);
  }
  const physicalRoot = await fs.promises.realpath(root);
  resolveSafe(path.relative(confinementRoot, physicalRoot), confinementRoot);
  return { root, confinementRoot };
};

/**
 * @param {string} cwd
 * @returns {FaeTool}
 */
export const makeGlobTool = cwd => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'glob',
      description:
        'Find paths matching a glob pattern, like `find` with globs. ' +
        '`*` matches within one path segment, `**` matches across segments; ' +
        'every other character is literal. Returns sorted paths relative to ' +
        'the searched directory.',
      parameters: {
        type: 'object',
        properties: {
          pattern: {
            type: 'string',
            description: 'Glob pattern, e.g. "src/**/*.js".',
          },
          dirPath: {
            type: 'string',
            description:
              'Relative path of the directory to search under. Defaults to ' +
              '"." (working directory).',
          },
        },
        required: ['pattern'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { pattern, dirPath = '.' } =
        /** @type {{ pattern: string, dirPath?: string }} */ (args);
      if (typeof pattern !== 'string' || pattern.length === 0) {
        throw new Error('pattern is required');
      }
      if (typeof dirPath !== 'string') {
        throw new Error('dirPath must be a string');
      }
      const { root, confinementRoot } = await resolveSearchRoot(cwd, dirPath);
      /** @type {string[]} */
      const matches = [];
      let truncated = false;
      for await (const batch of search.globPaths(root, pattern, {
        confinementRoot,
        deniedSegments: [...defaultDeniedSegments],
      })) {
        for (const match of batch) {
          if (matches.length >= GLOB_MAX_RESULTS) {
            truncated = true;
            break;
          }
          matches.push(match);
        }
        if (truncated) {
          break;
        }
      }
      if (matches.length === 0) {
        return `No paths match ${pattern}`;
      }
      const listing = matches.join('\n');
      return truncated
        ? `${listing}\n... (truncated at ${GLOB_MAX_RESULTS} results)`
        : listing;
    },
    help() {
      return 'Find paths matching a glob pattern (`*` within a segment, `**` across segments) under the working directory.';
    },
  });
};
harden(makeGlobTool);

/**
 * @param {string} cwd
 * @returns {FaeTool}
 */
export const makeGrepTool = cwd => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'grep',
      description:
        'Search file contents for an ECMAScript regular expression, like ' +
        '`grep -n`. Returns `file:line: text` matches in path-then-line ' +
        'order with 1-based line numbers and paths relative to the searched ' +
        'directory. Files that cannot be read are skipped, and long matching ' +
        'lines are truncated in the rendered result.',
      parameters: {
        type: 'object',
        properties: {
          pattern: {
            type: 'string',
            description:
              'Flagless, case-sensitive ECMAScript regular expression source, ' +
              'e.g. "TODO\\(". A conservative complexity check rejects ' +
              'nested quantifiers and some other high-risk structures.',
          },
          dirPath: {
            type: 'string',
            description:
              'Relative path of the directory to search under. Defaults to ' +
              '"." (working directory).',
          },
          glob: {
            type: 'string',
            description:
              'Only search files matching this glob pattern (optional).',
          },
        },
        required: ['pattern'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const {
        pattern,
        dirPath = '.',
        glob: globPattern,
      } = /** @type {{ pattern: string, dirPath?: string, glob?: string }} */ (
        args
      );
      if (typeof pattern !== 'string' || pattern.length === 0) {
        throw new Error('pattern is required');
      }
      if (typeof dirPath !== 'string') {
        throw new Error('dirPath must be a string');
      }
      if (globPattern !== undefined && typeof globPattern !== 'string') {
        throw new Error('glob must be a string');
      }
      try {
        // Compile once at the tool boundary so malformed sources get a
        // tool-shaped error before the engine starts walking the filesystem.
        RegExp(pattern);
      } catch {
        throw new Error(
          'pattern must be a valid ECMAScript regular expression',
        );
      }
      if (!safeRegex(pattern)) {
        throw new Error(
          'Regular expression fails a conservative complexity check',
        );
      }
      const { root, confinementRoot } = await resolveSearchRoot(cwd, dirPath);
      const paths =
        globPattern === undefined
          ? undefined
          : search.globPaths(root, globPattern, {
              confinementRoot,
              includeDirectories: false,
              deniedSegments: [...defaultDeniedSegments],
            });
      // Ask for one match beyond the cap so truncation is detectable
      // without misreporting an exactly-at-cap result as truncated.
      /** @type {GrepMatch[]} */
      const matches = [];
      for await (const batch of search.grepFiles(root, pattern, paths, {
        confinementRoot,
        deniedSegments: [...defaultDeniedSegments],
        maxResults: GREP_MAX_RESULTS + 1,
      })) {
        matches.push(...batch);
      }
      const truncated = matches.length > GREP_MAX_RESULTS;
      if (truncated) {
        matches.length = GREP_MAX_RESULTS;
      }
      if (matches.length === 0) {
        return `No matches for ${pattern}`;
      }
      const lines = matches.map(match => {
        const text =
          match.text.length > GREP_MAX_MATCH_CHARACTERS
            ? `${match.text.slice(
                0,
                GREP_MAX_MATCH_CHARACTERS,
              )}... (truncated at ${GREP_MAX_MATCH_CHARACTERS} characters)`
            : match.text;
        return `${match.file}:${match.line}: ${text}`;
      });
      if (truncated) {
        lines.push(`... (truncated at ${GREP_MAX_RESULTS} matches)`);
      }
      return lines.join('\n');
    },
    help() {
      return 'Search file contents for an ECMAScript regular expression under the working directory.';
    },
  });
};
harden(makeGrepTool);

/**
 * @param {string} cwd
 * @returns {FaeTool}
 */
export const makeRunCommandTool = cwd => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'runCommand',
      description:
        'Execute a shell command in the working directory. ' +
        'Returns stdout on success. Use for running npm scripts, git commands, ' +
        'linters, tests, and other CLI tools. Commands are run with a timeout.',
      parameters: {
        type: 'object',
        properties: {
          command: {
            type: 'string',
            description:
              'The shell command to execute (e.g., "npm test", "git status").',
          },
          timeout: {
            type: 'number',
            description:
              'Maximum execution time in milliseconds. Defaults to 30000 (30 seconds).',
          },
        },
        required: ['command'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { command, timeout = 30_000 } =
        /** @type {{ command: string, timeout?: number }} */ (args);
      if (!command) {
        throw new Error('command is required');
      }
      const { exec } = await import('child_process');
      const { promisify } = await import('util');
      const execAsync = promisify(exec);

      try {
        const { stdout, stderr } = await execAsync(command, {
          cwd,
          timeout,
          maxBuffer: 1024 * 1024,
        });
        const output = stdout + (stderr ? `\n[stderr]:\n${stderr}` : '');
        if (output.length > 50_000) {
          return `${output.slice(0, 50_000)}\n\n... (truncated, ${output.length} chars total)`;
        }
        return output || '(no output)';
      } catch (err) {
        const error =
          /** @type {Error & { stdout?: string, stderr?: string, code?: number }} */ (
            err
          );
        throw new Error(
          `Command failed (exit ${error.code ?? 'unknown'}):\n${error.stderr || error.message}`,
        );
      }
    },
    help() {
      return 'Execute a shell command in the working directory.';
    },
  });
};
harden(makeRunCommandTool);

/**
 * @param {import('@endo/eventual-send').ERef<object>} host
 * @returns {FaeTool}
 */
export const makeListPetnamesTool = host => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'list',
      description:
        'List petnames in your Endo directory. Takes no arguments. These are capability names, not filesystem paths. Use readSources for files or describeCapability for callable methods.',
      parameters: {
        type: 'object',
        additionalProperties: false,
        properties: {},
        required: [],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      assertToolArguments(toolSchema, args);
      const names = await E(host).list();
      return JSON.stringify(names, null, 2);
    },
    help() {
      return 'List all petnames in the Endo directory.';
    },
  });
};
harden(makeListPetnamesTool);

/**
 * @param {import('@endo/eventual-send').ERef<object>} host
 * @returns {FaeTool}
 */
export const makeLookupTool = host => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'lookup',
      description:
        'Look up a stored value by petname. This does not invoke methods; method and args are not accepted. Use describeCapability for signatures and examples, then exec (endo_exec on Codex) with E(ref).method(...).',
      parameters: {
        type: 'object',
        additionalProperties: false,
        properties: {
          petName: {
            type: 'string',
            description: 'The petname to look up.',
          },
        },
        required: ['petName'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      assertToolArguments(toolSchema, args);
      const { petName } = /** @type {{ petName: string }} */ (args);
      if (!petName) {
        throw new Error('petName is required');
      }
      const value = await E(host).lookup([petName]);
      if (value === undefined) {
        return 'undefined';
      }
      return renderToolResult(value);
    },
    help() {
      return 'Look up a stored value by petname.';
    },
  });
};
harden(makeLookupTool);

/**
 * @param {import('@endo/eventual-send').ERef<object>} host
 * @returns {FaeTool}
 */
export const makeStoreTool = host => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'store',
      description:
        'Store a JSON-serializable value under a petname. ' +
        'The value is persisted in the Endo daemon and can be retrieved with lookup.',
      parameters: {
        type: 'object',
        properties: {
          value: {
            description: 'The value to store (must be JSON-serializable).',
          },
          petName: {
            type: 'string',
            description: 'The petname to store the value under.',
          },
        },
        required: ['value', 'petName'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { value, petName } =
        /** @type {{ value: unknown, petName: string }} */ (args);
      if (petName === undefined) {
        throw new Error('petName is required');
      }
      await E(host).storeValue(value, petName);
      return `Stored value under "${petName}"`;
    },
    help() {
      return 'Store a JSON-serializable value under a petname.';
    },
  });
};
harden(makeStoreTool);

/**
 * @param {import('@endo/eventual-send').ERef<object>} host
 * @returns {FaeTool}
 */
export const makeRemoveTool = host => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'remove',
      description: 'Remove a petname from the Endo directory.',
      parameters: {
        type: 'object',
        properties: {
          petName: {
            type: 'string',
            description: 'The petname to remove.',
          },
        },
        required: ['petName'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { petName } = /** @type {{ petName: string }} */ (args);
      if (!petName) {
        throw new Error('petName is required');
      }
      await E(host).remove(petName);
      return `Removed "${petName}"`;
    },
    help() {
      return 'Remove a petname from the Endo directory.';
    },
  });
};
harden(makeRemoveTool);

/**
 * Meta-tool for adopting a capability from a mail message as a tool.
 * Adopted capabilities are placed in the tools/ directory and become
 * immediately available.
 *
 * @param {import('@endo/eventual-send').ERef<object>} host
 * @returns {FaeTool}
 */
/**
 * @param {import('@endo/eventual-send').ERef<object>} powers
 * @returns {FaeTool}
 */
export const makeSendTool = powers => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'send',
      description:
        'Send a message to another agent or the HOST. ' +
        'Strings are text content, edgeNames attach capabilities from your directory, ' +
        'petNames are the local names for those capabilities.',
      parameters: {
        type: 'object',
        properties: {
          recipient: {
            anyOf: [
              { type: 'string' },
              { type: 'array', items: { type: 'string' }, minItems: 1 },
            ],
            description:
              'Who to send to: a name such as "@host" or a path such as ["subagents", "researcher"]. Slashes in a string are not path separators.',
          },
          strings: {
            type: 'array',
            items: { type: 'string' },
            description: 'Text parts of the message.',
          },
          edgeNames: {
            type: 'array',
            items: { type: 'string' },
            description:
              'Labels for attached capabilities (as seen by the recipient).',
          },
          petNames: {
            type: 'array',
            items: {
              anyOf: [
                { type: 'string' },
                { type: 'array', items: { type: 'string' }, minItems: 1 },
              ],
            },
            description:
              'Your local names or arrays of path segments for the capabilities to attach.',
          },
        },
        required: ['recipient', 'strings'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const {
        recipient,
        strings = [],
        edgeNames = [],
        petNames = [],
      } = /** @type {{ recipient: string | string[], strings?: string[], edgeNames?: string[], petNames?: (string | string[])[] }} */ (
        args
      );
      if (!recipient) {
        throw new Error('recipient is required');
      }
      await E(powers).send(recipient, strings, edgeNames, petNames);
      return `Sent message to "${recipient}"`;
    },
    help() {
      return 'Send a message to another agent or the HOST.';
    },
  });
};
harden(makeSendTool);

/**
 * @param {import('@endo/eventual-send').ERef<object>} powers
 * @returns {FaeTool}
 */
export const makeReplyTool = powers => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'reply',
      description:
        'Reply to a specific message by number. The reply is automatically ' +
        'routed to the original sender — no need to know their pet name. ' +
        'Use this instead of send when responding to an incoming message.',
      parameters: {
        type: 'object',
        properties: {
          messageNumber: {
            type: 'integer',
            description: 'The message number to reply to.',
          },
          strings: {
            type: 'array',
            items: { type: 'string' },
            description: 'Text parts of the reply.',
          },
          edgeNames: {
            type: 'array',
            items: { type: 'string' },
            description:
              'Labels for attached capabilities (as seen by the recipient).',
          },
          petNames: {
            type: 'array',
            items: { type: 'string' },
            description: 'Your local petnames for the capabilities to attach.',
          },
        },
        required: ['messageNumber', 'strings'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const {
        messageNumber,
        strings = [],
        edgeNames = [],
        petNames = [],
      } = /** @type {{ messageNumber: number, strings?: string[], edgeNames?: string[], petNames?: string[] }} */ (
        args
      );
      if (messageNumber === undefined) {
        throw new Error('messageNumber is required');
      }
      if (!strings.some(text => text.trim().length > 0) && !edgeNames.length) {
        throw new Error(
          'strings must include at least one non-empty reply part',
        );
      }
      await E(powers).reply(
        BigInt(messageNumber),
        strings,
        edgeNames,
        petNames,
      );
      return `Replied to message #${messageNumber}`;
    },
    help() {
      return 'Reply to a message by number, automatically routing to the sender.';
    },
  });
};
harden(makeReplyTool);

/**
 * Tool: replace the interior of a message you previously sent.
 *
 * Pairs with the daemon `editMessage` capability.  Use this to correct
 * a prior reply, progressively reveal a long answer, or settle a
 * `done: false` placeholder ("Thinking...") into a final response.
 * Only the original sender may edit a message.
 *
 * @param {import('@endo/eventual-send').ERef<object>} powers
 * @returns {FaeTool}
 */
export const makeEditMessageTool = powers => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'editMessage',
      description:
        'Replace the interior of a message you previously sent. ' +
        'Use to correct a prior reply, settle a "Thinking..." placeholder ' +
        'into a final answer, or amend a settled message. Only the original ' +
        'sender may edit. The message keeps its number and reply linkage; ' +
        'the prior revision is preserved in messageHistory.',
      parameters: {
        type: 'object',
        properties: {
          messageNumber: {
            type: 'integer',
            description: 'The outbound message number to edit.',
          },
          strings: {
            type: 'array',
            items: { type: 'string' },
            description: 'New text parts of the message.',
          },
          edgeNames: {
            type: 'array',
            items: { type: 'string' },
            description:
              'Labels for attached capabilities (as seen by the recipient).',
          },
          petNames: {
            type: 'array',
            items: { type: 'string' },
            description: 'Your local petnames for the capabilities to attach.',
          },
          done: {
            type: 'boolean',
            description:
              'Defaults to true. Pass false to mark this revision as ' +
              'a partial submission (recipient should show a progress ' +
              'indicator); pass true once the message has settled.',
          },
        },
        required: ['messageNumber', 'strings'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const {
        messageNumber,
        strings = [],
        edgeNames = [],
        petNames = [],
        done,
      } = /** @type {{ messageNumber: number, strings?: string[], edgeNames?: string[], petNames?: string[], done?: boolean }} */ (
        args
      );
      if (messageNumber === undefined) {
        throw new Error('messageNumber is required');
      }
      const options = done === undefined ? undefined : harden({ done });
      await E(powers).editMessage(
        BigInt(messageNumber),
        strings,
        edgeNames,
        petNames,
        options,
      );
      return `Edited message #${messageNumber}${done === false ? ' (partial)' : ''}`;
    },
    help() {
      return 'Replace the interior of a message you previously sent.';
    },
  });
};
harden(makeEditMessageTool);

/**
 * Tool: return the ordered revision history of a message in your inbox
 * or outbox.  Pairs with the daemon `messageHistory` capability.  Use
 * to inspect how an inbound message evolved (helpful for "the human
 * changed their mind" reasoning) or to audit your own outbound
 * revisions.
 *
 * @param {import('@endo/eventual-send').ERef<object>} powers
 * @returns {FaeTool}
 */
export const makeMessageHistoryTool = powers => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'messageHistory',
      description:
        'Return the ordered revision history of a message in your inbox ' +
        'or outbox. Useful when you need to know what an earlier version ' +
        'of a message said (for example, when the sender amended their ' +
        'request after you began work). Returns an array of revisions, ' +
        'oldest first; the last entry is the current message.',
      parameters: {
        type: 'object',
        properties: {
          messageNumber: {
            type: 'integer',
            description: 'The message number to inspect.',
          },
        },
        required: ['messageNumber'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { messageNumber } = /** @type {{ messageNumber: number }} */ (args);
      if (messageNumber === undefined) {
        throw new Error('messageNumber is required');
      }
      const revisions = await E(powers).messageHistory(BigInt(messageNumber));
      return revisions;
    },
    help() {
      return 'Return the ordered revision history of a message.';
    },
  });
};
harden(makeMessageHistoryTool);

// Lifecycle promises are notification hooks, not values an inspector should await.
const mailLifecycleGuidance =
  'Raw listMessages()/followMessages() entries include lifecycle fields: ' +
  'dismissed resolves only after removal; request settled resolves after resolve/reject. ' +
  'Do not blindly await every field or await dismissed/settled while handling that message. ' +
  'Inspect explicit data fields (number, type, from, strings, names, done) instead. ' +
  'done means content complete, not task answered. Reply before dismissing. ' +
  'Floot automatically replies and dismisses its task after you finish; do not dismiss ' +
  'that task yourself or wait for its dismissal. Early dismissal breaks reply(number).';

/**
 * @param {import('@endo/eventual-send').ERef<object>} powers
 * @returns {FaeTool}
 */
export const makeListMessagesTool = powers => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'listMessages',
      description:
        'List messages in your inbox. Returns an array of message summaries ' +
        `with number, from, and edge names. ${mailLifecycleGuidance}`,
      parameters: {
        type: 'object',
        properties: {},
        required: [],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },

    async execute(_args) {
      return E(powers).listMessages();
    },
    help() {
      return `List messages in your inbox. ${mailLifecycleGuidance}`;
    },
  });
};
harden(makeListMessagesTool);

/**
 * @param {import('@endo/eventual-send').ERef<object>} powers
 * @returns {FaeTool}
 */
export const makeDismissTool = powers => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'dismiss',
      description: `Dismiss a processed message from your inbox by number. ${mailLifecycleGuidance}`,
      parameters: {
        type: 'object',
        properties: {
          messageNumber: {
            type: 'integer',
            description: 'The message number to dismiss (integer).',
          },
        },
        required: ['messageNumber'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { messageNumber } = /** @type {{ messageNumber: number }} */ (args);
      if (messageNumber === undefined) {
        throw new Error('messageNumber is required');
      }
      await E(powers).dismiss(BigInt(messageNumber));
      return `Dismissed message #${messageNumber}`;
    },
    help() {
      return `Dismiss a processed message from your inbox by number. ${mailLifecycleGuidance}`;
    },
  });
};
harden(makeDismissTool);

/**
 * Meta-tool for adopting a capability from a mail message as a tool.
 * Adopted capabilities are placed in the tools/ directory and become
 * immediately available.
 *
 * @param {import('@endo/eventual-send').ERef<object>} host
 * @returns {FaeTool}
 */
export const makeAdoptToolTool = host => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'adoptTool',
      description:
        'Adopt a capability from a mail message and install it as a tool. ' +
        'The adopted capability must implement the FaeTool interface (schema, execute, help). ' +
        'Use its advertised function name from the next tool list.',
      parameters: {
        type: 'object',
        properties: {
          messageNumber: {
            type: 'integer',
            description:
              'The message number containing the tool capability (integer).',
          },
          edgeName: {
            type: 'string',
            description: 'The edge name (label) of the tool in the message.',
          },
          toolName: {
            type: 'string',
            description:
              'Name for the tool in the tools/ directory (e.g., "my-tool").',
          },
        },
        required: ['messageNumber', 'edgeName', 'toolName'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { messageNumber, edgeName, toolName } =
        /** @type {{ messageNumber: number, edgeName: string, toolName: string }} */ (
          args
        );
      if (messageNumber === undefined || !edgeName || !toolName) {
        throw new Error('messageNumber, edgeName, and toolName are required');
      }
      await E(host).adopt(BigInt(messageNumber), edgeName, ['tools', toolName]);
      return (
        `Adopted tool from message #${messageNumber} under tools/${toolName}. ` +
        'Call it by the function name advertised in the next tool list. ' +
        'A built-in or conflicting name can prevent installation.'
      );
    },
    help() {
      return 'Adopt a capability from a mail message and install it as a tool.';
    },
  });
};
harden(makeAdoptToolTool);

/**
 * @param {object} host
 */
export const makeAdoptTool = host => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'adopt',
      description:
        'Adopt a value from an incoming package message, giving it a pet name. ' +
        'Edge names are the labels the sender attached to values in the package ' +
        '(the @name references in the message text).',
      parameters: {
        type: 'object',
        properties: {
          messageNumber: {
            type: 'integer',
            description: 'The message number containing the value (integer).',
          },
          edgeName: {
            type: 'string',
            description: 'The edge name (label) of the value in the message.',
          },
          petName: {
            type: 'string',
            description:
              'The pet name to give the adopted value in your directory.',
          },
        },
        required: ['messageNumber', 'edgeName', 'petName'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { messageNumber, edgeName, petName } =
        /** @type {{ messageNumber: number, edgeName: string, petName: string }} */ (
          args
        );
      if (messageNumber === undefined || !edgeName || !petName) {
        throw new Error('messageNumber, edgeName, and petName are required');
      }
      await E(host).adopt(BigInt(messageNumber), edgeName, petName);
      return `Adopted "${edgeName}" from message #${messageNumber} as "${petName}".`;
    },
    help() {
      return 'Adopt a value from a mail message into your petname directory.';
    },
  });
};
harden(makeAdoptTool);

/**
 * Create a general-purpose exec tool that lets the agent run arbitrary
 * JavaScript with access to its own guest powers and E (eventual send).
 * Code runs in a Compartment with powers, E, harden, and console as
 * endowments, so the agent can adopt, join channels, post, and compose
 * multi-step operations in a single tool call.
 *
 * @param {import('@endo/eventual-send').ERef<object>} powers
 * @returns {FaeTool}
 */
/**
 * Strip a wrapping markdown code fence from a code string. Models frequently
 * echo the fenced style used in tool descriptions and hand back
 * ```` ```js\n…\n``` ```` as the `code` argument; the backticks are then a
 * SyntaxError inside the Compartment, so a perfectly good multiline snippet
 * "fails to run". Only strips when the ENTIRE trimmed string is one fenced
 * block (optionally tagged with a language), leaving inline backticks in real
 * code untouched.
 *
 * @param {string} code
 * @returns {string}
 */
const stripCodeFence = code => {
  const trimmed = code.trim();
  const fenced = /^```[^\n`]*\n([\s\S]*?)\n?```$/.exec(trimmed);
  return fenced ? fenced[1] : code;
};

/**
 * What to tell a model whose code did not parse. The advice has to fit the
 * cause: told "no markdown fences" about code that had none, a model resends
 * the same thing with something else changed.
 *
 * @param {string} code
 * @param {string} message - the engine's message; it carries no position.
 * @returns {string}
 */
export const describeParseFailure = (code, message) => {
  const hints = [];
  if (
    /SES_IMPORT_REJECTED|import expression|import statement|import\.meta/i.test(
      message,
    )
  ) {
    hints.push(
      'exec has no import, import() or require: there is no module loader and no Node built-ins. Reach files and everything else outside through capabilities: E(powers).lookup(...). This evaluator refuses the characters "import(" anywhere in the source, even inside a string or a comment — so if you are writing a file that contains a dynamic import, build that text as "imp" + "ort(".',
    );
  } else if (/SES_HTML_COMMENT_REJECTED|html comment/i.test(message)) {
    hints.push(
      'The source contains an HTML comment marker (<!-- or -->), which this evaluator refuses even inside a string. Write it as "<!" + "--" and "--" + ">".',
    );
  } else {
    // A fence that was stripped before evaluating is not the problem; one
    // that is still there (prose around it, or only half of it) is.
    if (stripCodeFence(code) === code && code.includes('```')) {
      hints.push(
        'Send raw JavaScript in the "code" argument, without markdown fences or any prose around the code.',
      );
    }
    // The fences' own backticks are not template literals.
    if (code.replace(/```/g, '').includes('`')) {
      hints.push(
        'The code uses template literals. If one of them holds text that itself contains a backtick or ${ (a shader, a template, markdown), that inner backtick ends the literal and the rest is parsed as code — a common cause of "Unexpected identifier". Build such text from single-quoted strings joined together, or escape each inner backtick and ${.',
      );
    }
    if (/await is only valid|Unexpected reserved word/.test(message)) {
      hints.push(
        'await works at the top level of the code, but not inside a nested function unless that function is async.',
      );
    }
  }
  if (hints.length === 0) {
    hints.push('Check the code for syntax errors and send it again.');
  }
  return `Could not parse the code (${message}). ${hints.join(' ')}`;
};
harden(describeParseFailure);

export const makeExecTool = powers => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'exec',
      description: [
        'Execute JavaScript code with access to your guest powers. ' +
          'The code runs as an async function body (top-level await works). ' +
          'Use a top-level return to produce the tool result, e.g. return await E(powers).list(); ' +
          'A final expression or an unreturned nested IIFE does not return a result. ' +
          'console output goes to daemon logs, not the tool result.\n\n' +
          'Available globals:\n' +
          '- powers: your guest interface (adopt, reply, send, lookup, list, followMessages, etc.)\n' +
          '- E: eventual send — use E(ref).method() for all remote calls\n' +
          '- harden: freeze objects for safe passing\n' +
          '- console: for logging\n' +
          '- sleep(ms): await it to wait; the compartment has no timers\n\n' +
          'Nothing else is in scope. A petname is NOT a variable: reach a stored ' +
          'object with const workspace = await E(powers).lookup("workspace"); at ' +
          'the top of every call that uses it (each call is a fresh function ' +
          'body; nothing carries over). A name you never declared does not ' +
          'throw here, it reads as undefined — so the error Cannot deliver ' +
          '"someMethod" to target; typeof target is "undefined" means a name in ' +
          'your code was never declared or looked up.\n\n' +
          'The code runs under SES lockdown, which surprises callers who expect a ' +
          'normal environment:\n' +
          '- No Date.now() or new Date() — they throw. Pass a timestamp in, or ' +
          'let a capability supply one.\n' +
          '- No Math.random(), no setTimeout/setInterval. Use sleep(ms) to wait ' +
          'between polls within one call.\n' +
          '- No import, import() or require: there is no module loader and no ' +
          'Node built-ins (fs, path, child_process). Files, network and ' +
          'everything else outside come from capabilities reached through ' +
          'powers.\n' +
          '- The code is JavaScript source inside a JSON string. To build a file ' +
          'that itself contains backticks or ${ (a shader, a template, ' +
          'markdown), do not put it in a template literal — the inner backtick ' +
          'ends the literal. Use single-quoted strings joined together, or ' +
          'escape each inner backtick and ${.\n' +
          '- The result is JSON-serialized for the model. BigInts render as ' +
          'decimal strings, so a stat() or workflow status can be returned as ' +
          'it came. A remote capability is described by its method names.\n\n' +
          'Example — adopt a channel, join it, and post a reply:\n' +
          '```\n' +
          'await E(powers).adopt(13n, "danzone", "my-channel");\n' +
          'const channel = await E(powers).lookup("my-channel");\n' +
          'const member = await E(channel).join("fae");\n' +
          'await E(member).post(["Hello from fae!"], [], []);\n' +
          'return "Posted to channel";\n' +
          '```',
        'For an adopted tool, use const tool = await E(powers).lookup(["tools", "<petname>"]); ' +
          'return await E(tool).execute(args);',
        mailLifecycleGuidance,
      ].join('\n\n'),
      parameters: {
        type: 'object',
        properties: {
          code: {
            type: 'string',
            description:
              'JavaScript code to execute. Runs as an async function body. ' +
              'Use E(powers).method() for guest operations. Return a result.',
          },
        },
        required: ['code'],
        additionalProperties: false,
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      assertToolArguments(toolSchema, args);
      const { code } = /** @type {{ code: string }} */ (args);
      if (!code) {
        throw new Error('code is required');
      }
      // Tolerate a markdown-fenced snippet (a common model output) so multiline
      // code isn't rejected for its wrapping backticks.
      const source = stripCodeFence(code);
      // Wrap in an async IIFE so top-level await works
      const wrappedSource = `(async (powers, E, harden, console, sleep) => {\n${source}\n})`;
      const c = new Compartment({
        __options__: true,
        globals: { BigInt },
      });
      let fn;
      try {
        fn = c.evaluate(wrappedSource);
      } catch (err) {
        // A parse failure here is almost always malformed code from the model.
        // Return the error as the tool result (rather than throwing) with a
        // nudge to resend clean source, so the model can self-correct on the
        // next round instead of the turn aborting.
        const message = err instanceof Error ? err.message : String(err);
        throw new Error(describeParseFailure(code, message));
      }
      // The compartment has no timers, so an agent watching something change
      // (a workflow reaching await-approval, a build finishing) could not wait
      // inside a single call and had to spin or burn a turn per poll. `sleep`
      // is the host's timer, handed in deliberately: it grants delay, nothing
      // else, to code that already holds this guest's full authority.
      const sleep = ms =>
        new Promise(resolve => {
          setTimeout(resolve, Math.max(0, Number(ms) || 0));
        });
      const result = await fn(powers, E, harden, console, sleep);
      if (result === undefined) {
        return 'done (no return value). Use a top-level return to produce a result (for example: return await E(powers).list();). Final expressions and unreturned nested functions do not return a result; console output goes to daemon logs. Any effects already performed still happened: do not repeat them just to obtain output.';
      }
      return renderToolResult(result);
    },
    help() {
      return (
        'Execute JavaScript code with access to guest powers, E, and harden. ' +
        'Use top-level return for the result; console output is only logged. ' +
        'Use for multi-step operations like adopting values, joining channels, ' +
        `and posting messages in a single call. ${mailLifecycleGuidance}`
      );
    },
  });
};
harden(makeExecTool);

/**
 * Create a readChannel tool that returns a formatted transcript of
 * channel messages with IDs, authors, and thread structure.
 *
 * @param {import('@endo/eventual-send').ERef<object>} powers
 * @returns {FaeTool}
 */
export const makeReadChannelTool = powers => {
  /** @type {ToolSchema} */
  const toolSchema = harden({
    type: 'function',
    function: {
      name: 'readChannel',
      description:
        'Read messages from a channel. Returns a transcript with ' +
        'message IDs, authors, thread structure, and content. ' +
        'Use the message ID in the replyTo parameter of post() to ' +
        'reply to a specific message thread.',
      parameters: {
        type: 'object',
        properties: {
          channelName: {
            type: 'string',
            description: 'Pet name of the channel to read.',
          },
          count: {
            type: 'integer',
            description: 'Number of recent messages to return (default: 20).',
          },
        },
        required: ['channelName'],
      },
    },
  });

  return harden({
    schema() {
      return toolSchema;
    },
    async execute(args) {
      const { channelName, count = 20 } =
        /** @type {{ channelName: string, count?: number }} */ (args);
      if (!channelName) {
        throw new Error('channelName is required');
      }
      const channel = await E(powers).lookup(channelName);
      const rawMessages = await E(channel).listMessages();
      const messages = /** @type {any[]} */ (rawMessages);

      // Build member name lookup
      /** @type {Map<string, string>} */
      const memberNames = new Map();
      try {
        const adminId = await E(channel).getMemberId();
        const adminName = await E(channel).getProposedName();
        memberNames.set(adminId, adminName);
      } catch {
        // not available
      }
      try {
        const members = /** @type {any[]} */ (await E(channel).getMembers());
        for (const m of members) {
          memberNames.set(m.memberId, m.proposedName || m.invitedAs);
        }
      } catch {
        // not available
      }

      const shown = messages.slice(-count);
      const lines = [];
      for (const msg of shown) {
        const author = memberNames.get(msg.memberId) || msg.memberId;
        const text = Array.isArray(msg.strings) ? msg.strings.join('') : '';
        const replyTo = msg.replyTo ? ` (reply to #${msg.replyTo})` : '';
        // eslint-disable-next-line @endo/restrict-comparison-operands
        const preview = text.length > 300 ? `${text.slice(0, 300)}...` : text;
        lines.push(`[#${msg.number}] ${author}${replyTo}: ${preview}`);
      }
      return lines.join('\n');
    },
    help() {
      return (
        'Read channel messages with IDs, authors, and thread info. ' +
        'Use message IDs to reply to specific threads.'
      );
    },
  });
};
harden(makeReadChannelTool);
