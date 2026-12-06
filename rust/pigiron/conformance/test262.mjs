// @ts-check

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  createReadStream,
  createWriteStream,
  readFileSync,
  readdirSync,
} from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

import { CORE_SCHEMA, load } from 'js-yaml';

/** @typedef {{ phase: string, type: string }} Negative */
/**
 * @typedef {object} Outcome
 * @property {string} outcome
 * @property {string} [reason]
 * @property {number} [excludedScriptProfile]
 * @property {string} [detail]
 * @property {string} [applicabilityDetail]
 * @property {unknown} [reply]
 */
/**
 * @typedef {Outcome & {
 *   path: string, variant: string, flags?: string[], features?: string[],
 *   includes?: string[], locale?: string[], negative?: Negative
 * }} Entry
 */
/** @typedef {{variant: string, reason: string, detail: string} & ({scriptProfiles: number[], sourceSha256: string} | {scriptProfiles?: undefined, sourceSha256?: undefined})} CaseExclusion */
/**
 * @typedef {object} Profile
 * @property {string} corpusRevision
 * @property {string} corpusTreeSha256
 * @property {string} language
 * @property {string} lockdown
 * @property {boolean} exclusionLedgerReviewed
 * @property {Record<string, string[]>} excludedPrefixes
 * @property {Record<string, string[]>} excludedFeatures
 * @property {Record<string, CaseExclusion>} caseExclusions
 * @property {Record<string, {outcome: 'unexecuted' | 'excluded' | 'unclassified', reason: string, detail: string}>} hostCapabilityReviews
 * @property {Record<string, {outcome: 'unexecuted', detail: string} | {outcome: 'excluded', reason: string, detail: string}>} runtimeCompilationReviews
 * @property {Record<string, string[]>} shards
 */

const profilePath = fileURLToPath(new URL('./profile.json', import.meta.url));
const profileBytes = readFileSync(profilePath);
/** @type {Profile} */
const profile = JSON.parse(profileBytes.toString('utf8'));
const runnerPath = fileURLToPath(import.meta.url);
const sha256 = () => createHash('sha256');
const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });

/** @param {string} name @param {Entry[]} cases */
const developmentShard = (name, cases) => {
  if (name === 'proxy-reflect-development') {
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          (entry.path.startsWith('test/built-ins/Proxy/') ||
            entry.path.startsWith('test/built-ins/Reflect/') ||
            entry.features?.includes('Proxy')),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'json-development') {
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          entry.path.startsWith('test/built-ins/JSON/'),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'object-descriptor-family-development') {
    const prefixes = [
      'test/built-ins/Object/create/',
      'test/built-ins/Object/defineProperties/',
      'test/built-ins/Object/defineProperty/',
      'test/built-ins/Object/getOwnPropertyDescriptor/',
      'test/built-ins/Object/getOwnPropertyDescriptors/',
    ];
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          prefixes.some(prefix => entry.path.startsWith(prefix)),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'bigint-operators-development') {
    const operators =
      /^test\/language\/expressions\/(?:bitwise-and|bitwise-not|bitwise-or|bitwise-xor|exponentiation|left-shift|right-shift|unsigned-right-shift)\/bigint(?:-[^/]+)?\.js$/u;
    const compoundReferences =
      /^test\/language\/expressions\/compound-assignment\/left-hand-side-(?:property-reference-topropertykey-once|private-reference-(?:accessor-property|data-property|method|readonly-accessor-property))-(?:bitand|bitor|bitxor|exp|lshift|rshift|srshift)\.js$/u;
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          (operators.test(entry.path) ||
            compoundReferences.test(entry.path) ||
            entry.path.startsWith('test/built-ins/Math/pow/')),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'object-enumeration-development') {
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          entry.variant === 'strict' &&
          (entry.path.startsWith('test/built-ins/Object/entries/') ||
            entry.path.startsWith('test/built-ins/Object/values/')),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'bigint-comparison-development') {
    const operators =
      /^test\/language\/expressions\/(?:equals|does-not-equals|strict-equals|strict-does-not-equals|less-than|less-than-or-equal|greater-than|greater-than-or-equal)\/bigint-[^/]+\.js$/u;
    const radixLoop = 'test/built-ins/BigInt/prototype/toString/a-z.js';
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          (operators.test(entry.path) || entry.path === radixLoop),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'bigint-boxing-development') {
    const companions = new Set([
      'test/built-ins/Object/bigint.js',
      'test/built-ins/Object/prototype/toString/Object.prototype.toString.call-bigint.js',
      'test/built-ins/Number/bigint-conversion.js',
      'test/language/expressions/typeof/bigint.js',
    ]);
    const wrapperOperators =
      /^test\/language\/expressions\/[^/]+\/bigint-(?:wrapped-values|non-primitive|and-object)\.js$/;
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          (entry.path.startsWith('test/built-ins/BigInt/') ||
            companions.has(entry.path) ||
            wrapperOperators.test(entry.path)),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'array-string-development') {
    const prefixes = [
      'test/built-ins/Array/prototype/toString/',
      'test/built-ins/TypedArray/prototype/toString/',
      'test/built-ins/TypedArray/prototype/join/',
    ];
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          (entry.path === 'test/built-ins/TypedArray/prototype/toString.js' ||
            prefixes.some(prefix => entry.path.startsWith(prefix))),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'string-from-code-point-development') {
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          (entry.path.startsWith('test/built-ins/String/fromCodePoint/') ||
            entry.path === 'test/staging/sm/String/fromCodePoint.js'),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'weak-collections-development') {
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          /^test\/built-ins\/Weak(?:Map|Set)\//u.test(entry.path),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'finalization-registry-development') {
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          entry.variant === 'strict' &&
          entry.features?.includes('FinalizationRegistry'),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'numeric-globals-development') {
    const builtins =
      /^test\/built-ins\/(?:Number\/)?(?:isFinite|isNaN|parseInt|parseFloat)\//u;
    const companions = new Set([
      'test/built-ins/Number/parseInt.js',
      'test/built-ins/Number/parseFloat.js',
      'test/staging/sm/Number/parseInt-01.js',
      'test/staging/sm/global/parseInt-01.js',
    ]);
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          (builtins.test(entry.path) || companions.has(entry.path)),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'array-search-development') {
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          /^test\/built-ins\/Array\/prototype\/(?:indexOf|lastIndexOf|includes)\//u.test(
            entry.path,
          ),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'regexp-modifiers-development') {
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          entry.features?.includes('regexp-modifiers'),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'regexp-unicode-properties-development') {
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          entry.features?.includes('regexp-unicode-property-escapes') &&
          !entry.features.includes('regexp-v-flag'),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (name === 'typed-array-set-development') {
    const table = readFileSync(
      new URL(
        '../spec/registries/typed-array-set-test262.tsv',
        import.meta.url,
      ),
      'utf8',
    );
    if (
      sha256().update(table).digest('hex') !==
      '673206ebd950181eb6f25e09d25d4d00a1504c1bc7cb9725198f533afb5ee38c'
    ) {
      throw Error(`${name} differs from its reviewed case inventory`);
    }
    return table
      .trimEnd()
      .split('\n')
      .slice(1)
      .map(line => {
        const [path, variant] = line.split('\t', 2);
        return `${path}#${variant}`;
      });
  }
  if (
    name === 'array-callback-methods-development' ||
    name === 'array-reduction-development'
  ) {
    const reductions = name === 'array-reduction-development';
    const methods = reductions
      ? ['reduce', 'reduceRight']
      : ['every', 'filter', 'forEach', 'map', 'some'];
    const prefixes = methods.map(
      method => `test/built-ins/Array/prototype/${method}/`,
    );
    if (!reductions) prefixes.push('test/built-ins/Array/Symbol.species/');
    return cases
      .filter(
        entry =>
          entry.outcome === 'unexecuted' &&
          prefixes.some(prefix => entry.path.startsWith(prefix)),
      )
      .map(entry => `${entry.path}#${entry.variant}`);
  }
  if (
    name === 'bigint-arithmetic-development' ||
    name === 'string-char-code-at-development'
  ) {
    const charCodeAt = name === 'string-char-code-at-development';
    const file = charCodeAt
      ? 'string-char-code-at-test262.tsv'
      : 'bigint-arithmetic-test262-cases.tsv';
    const digest = charCodeAt
      ? 'e785ffa54ad15c728d3139ca4e5a45849b123825493cdfdafbbe162affec9af3'
      : '0939ba4940bd977334d32dd39c3da999cc5c7d7ed5e3f9146ee68f53adf0d9ae';
    const source = readFileSync(
      new URL(`../spec/registries/${file}`, import.meta.url),
      'utf8',
    );
    if (sha256().update(source).digest('hex') !== digest) {
      throw Error(`${name} differs from its reviewed case inventory`);
    }
    const rows = source.trimEnd().split('\n');
    if (charCodeAt) {
      return rows
        .slice(1)
        .map(line => line.split('\t', 4))
        .filter(
          ([, variant, , outcome]) =>
            variant === 'strict' &&
            outcome !== 'excluded' &&
            outcome !== 'unclassified',
        )
        .map(([path, variant]) => `${path}#${variant}`);
    }
    return rows.filter(id => id.endsWith('#strict'));
  }
  const reviewedInventories = {
    'async-generators-development': {
      file: 'async-iteration-test262-cases.tsv',
      family: 'successor',
      count: 4391,
      tableDigest:
        '0ce44b5d802fe86a6bdf82c53ff054e01dc1afcd00b2835c8a002be4dc7a8d39',
      idsDigest:
        'b0c6a1657ede49731f99c6b3a496a12d23ec861753c585fbc48cf2e269da4b9d',
    },
    'assignment-patterns-development': {
      file: 'assignment-patterns-test262-cases.tsv',
      family: undefined,
      count: 602,
      tableDigest:
        '093853d9c0021751618d40938aa82b549b10f6e20612a958a22ff00d2572734c',
      idsDigest:
        '191d17b8fb21f9ba1c7158cdf18f861006a43aa0f771b8f6f5867368d373f546',
    },
    'regexp-development': {
      file: 'regexp-test262-cases.tsv',
      family: 'development',
      count: 81,
      tableDigest:
        'a34ddd21bc57bf97121195ce8f6844f5c207b46d93ae7b8827b49b5029711025',
      idsDigest:
        '6be3d11933db6b2373e64e28ac74d790a724d214412d6e8a88ebed9993d74b0a',
    },
    'regexp-audit': {
      file: 'regexp-test262-cases.tsv',
      family: 'audit',
      count: 2369,
      tableDigest:
        'a34ddd21bc57bf97121195ce8f6844f5c207b46d93ae7b8827b49b5029711025',
      idsDigest:
        '36cb25b416d0327e03751a0149fedf7ceb54716e6b3aba9b3bb6f324bb8265ea',
    },
    'async-generators-audit': {
      file: 'async-generators-test262-audit.tsv',
      family: undefined,
      count: 78,
      tableDigest:
        '5a97b1f556e28ca6571c1bb14261ab37654884f5811cca860357a75a6dd3f32d',
      idsDigest:
        'c66bfe840d883a6ed1bdac1b1297ed3bd6e5c44962ee0a7078ceb2c79bb5ae09',
    },
  };
  if (
    name === 'async-generators-development' ||
    name === 'async-generators-audit' ||
    name === 'assignment-patterns-development' ||
    name === 'regexp-development' ||
    name === 'regexp-audit'
  ) {
    const { file, family, count, tableDigest, idsDigest } =
      reviewedInventories[name];
    const source = readFileSync(
      new URL(`../spec/registries/${file}`, import.meta.url),
      'utf8',
    );
    if (sha256().update(source).digest('hex') !== tableDigest) {
      throw Error(`${name} differs from its reviewed case table`);
    }
    const ids = source
      .trimEnd()
      .split('\n')
      .slice(1)
      .map(line => line.split('\t'))
      .filter(fields => family === undefined || fields[1] === family)
      .map(fields => fields[0]);
    if (
      ids.length !== count ||
      sha256()
        .update(`${ids.join('\n')}\n`)
        .digest('hex') !== idsDigest
    ) {
      throw Error(`${name} differs from its reviewed case inventory`);
    }
    return ids;
  }
  const inventories = new Map([
    [
      'base-classes-development',
      [
        'base-classes',
        '20c8ad78916a2c3ee438a0dbc4d9f878f7e01268f2eaf07d7640724beae7be53',
      ],
    ],
    [
      'derived-classes-development',
      [
        'derived-classes',
        'd0ab0560eee13403ea26ef8f4ec9ae59c82c8facfc12f8e36548dd137fb5ce30',
      ],
    ],
    [
      'reflect-call-development',
      [
        'reflect-call',
        'cfb583c58ebfec79a3889fc1365e40dac9b56f80d740604545c17abfaf374e56',
        '591053a4439cf07c59f6a2967569c96ae67ee95133967321f4a8f5b771e9b9a5',
      ],
    ],
    [
      'async-iteration-development',
      [
        'async-iteration',
        '0c2a6e7240a0c90ee7756ed4963e3db301296f2ff6efb1fccfcbbeda8652cef5',
        '0ce44b5d802fe86a6bdf82c53ff054e01dc1afcd00b2835c8a002be4dc7a8d39',
      ],
    ],
    [
      'optional-chains-and-logical-assignment-development',
      [
        'optional-chains-and-logical-assignment',
        '8bbe1fb2ec4fb20a45304bdc7726bb3962d29cc1568876c0dd2e815db55c8a6b',
        '8defd89a54d6d63fb2f187077955d9c1ea8c7fb83bc46fc94a42feca24a72539',
      ],
    ],
    [
      'private-class-elements-development',
      [
        'private-class-elements',
        '550ec7793b79ae03e1e5f91d2904f486eed47647ce7c1ab758f6fc93b59f611e',
        '3369c9b51150f9d63b0b59cb5036b54fb47a6c59d3d9259c2b06ff6f7968ca2f',
      ],
    ],
    [
      'public-class-elements-development',
      [
        'public-class-elements',
        '226fd493fbba10a004abc4537a49bf446f3117411d3d9889dc8f0ecc9625edd9',
        '33aef2cd4cb41dcb54a22469b7a4b4e12a8eb6d328a7dbac48b6e94296bf827d',
      ],
    ],
    [
      'arguments-object-development',
      [
        'arguments-object',
        '8a79e7dfb036bb74ce91240bc565e7f242b53d8f4467a1575cb6e994b75ebace',
        '5e7e4bf3c7c094aca3afb6ca2b34a80a8aa5764df7c7e22aef28dc912b791488',
      ],
    ],
  ]);
  const inventory = inventories.get(name);
  if (!inventory) return profile.shards[name];
  const [catalog, expected, expectedTable] = inventory;
  const path = new URL(
    `../spec/registries/${catalog}-test262-cases.tsv`,
    import.meta.url,
  );
  const source = readFileSync(path, 'utf8');
  const lines = source.trimEnd().split('\n');
  const ids = lines.slice(1).map(line => line.split('\t', 1)[0]);
  const digest = sha256()
    .update(`${ids.join('\n')}\n`)
    .digest('hex');
  if (digest !== expected) {
    throw Error(`${name} differs from its reviewed case inventory`);
  }
  // These inventories retain the applicability of excluded and review rows.
  if (expectedTable) {
    if (sha256().update(source).digest('hex') !== expectedTable) {
      throw Error(`${name} differs from its reviewed applicability decisions`);
    }
    return lines
      .slice(1)
      .map(line => line.split('\t'))
      .filter(fields =>
        catalog === 'async-iteration'
          ? fields[1] === 'profile40'
          : fields[2] === 'unexecuted',
      )
      .map(fields => fields[0]);
  }
  return ids;
};

const knownFlags = new Set([
  'onlyStrict',
  'noStrict',
  'module',
  'raw',
  'async',
  'generated',
  'CanBlockIsFalse',
  'CanBlockIsTrue',
  'non-deterministic',
]);
const knownKeys = new Set([
  'description',
  'features',
  'includes',
  'flags',
  'esid',
  'author',
  'es5id',
  'es6id',
  'info',
  'locale',
  'negative',
]);

/** @param {string} root @param {string} prefix @returns {string[]} */
const filesUnder = (root, prefix) =>
  readdirSync(join(root, prefix), { withFileTypes: true }).flatMap(entry => {
    const path = `${prefix}/${entry.name}`;
    if (entry.isDirectory()) return filesUnder(root, path);
    if (entry.isFile()) return [path];
    throw Error(`Unexpected non-file in corpus: ${path}`);
  });

/** @param {unknown} value @returns {value is string[]} */
const isStringArray = value =>
  Array.isArray(value) &&
  value.every(item => typeof item === 'string' && item.length > 0);

/** @param {string} source @param {Set<string>} features */
const readMetadata = (source, features) => {
  const frontmatter = /\/\*---([\s\S]*?)---\*\//u.exec(source);
  if (!frontmatter) throw Error('missing Test262 metadata');
  const value = load(frontmatter[1], { schema: CORE_SCHEMA });
  if (!value || typeof value !== 'object' || Array.isArray(value)) {
    throw Error('expected Test262 metadata mapping');
  }
  const metadata = /** @type {Record<string, unknown>} */ (value);
  const unknownKeys = Object.keys(metadata).filter(key => !knownKeys.has(key));
  if (unknownKeys.length)
    throw Error(`unknown metadata keys: ${unknownKeys.join(', ')}`);
  const {
    flags = [],
    features: required = [],
    includes = [],
    locale = [],
    negative: rawNegative,
  } = metadata;
  if (
    !isStringArray(flags) ||
    !isStringArray(required) ||
    !isStringArray(includes) ||
    !isStringArray(locale)
  ) {
    throw Error(
      'expected string arrays for flags, features, includes and locale',
    );
  }
  const unknownFlags = flags.filter(flag => !knownFlags.has(flag));
  if (unknownFlags.length)
    throw Error(`unknown flags: ${unknownFlags.join(', ')}`);
  const unknownFeatures = required.filter(feature => !features.has(feature));
  if (unknownFeatures.length)
    throw Error(`unknown features: ${unknownFeatures.join(', ')}`);
  if (
    flags.includes('onlyStrict') &&
    flags.some(flag => ['noStrict', 'raw', 'module'].includes(flag))
  ) {
    throw Error('conflicting execution variant flags');
  }
  if (
    flags.includes('noStrict') &&
    flags.some(flag => ['raw', 'module'].includes(flag))
  ) {
    throw Error('conflicting execution variant flags');
  }
  if (flags.includes('raw') && (flags.includes('async') || includes.length)) {
    throw Error('raw case requests harness files');
  }
  const negative = /** @type {Negative | undefined} */ (rawNegative);
  if (
    negative !== undefined &&
    (!negative ||
      typeof negative !== 'object' ||
      Object.keys(negative).length !== 2 ||
      !['parse', 'runtime', 'resolution'].includes(negative.phase) ||
      typeof negative.type !== 'string' ||
      !/^[A-Za-z_$][\w$]*$/u.test(negative.type) ||
      (negative.phase === 'resolution' && !flags.includes('module')))
  ) {
    throw Error('invalid negative phase or type');
  }
  const body =
    source.slice(0, frontmatter.index) +
    source.slice(frontmatter.index + frontmatter[0].length);
  return { flags, features: required, includes, locale, negative, body };
};

/** @param {ReturnType<typeof readMetadata>} metadata */
const variantsFor = ({ flags }) => {
  if (flags.includes('module')) return ['module'];
  if (flags.includes('raw')) return ['raw'];
  if (flags.includes('onlyStrict')) return ['strict'];
  if (flags.includes('noStrict')) return ['sloppy'];
  return ['strict', 'sloppy'];
};

/** @param {string} path @param {string} variant @param {ReturnType<typeof readMetadata>} metadata @param {Set<string>} proposed @param {number | undefined} scriptProfile @param {string} sourceSha256 @returns {Outcome} */
const classify = (
  path,
  variant,
  metadata,
  proposed,
  scriptProfile,
  sourceSha256,
) => {
  const { flags, features, locale, body } = metadata;
  const explicit = profile.caseExclusions[path];
  if (
    explicit?.variant === variant &&
    (explicit.scriptProfiles === undefined ||
      (scriptProfile !== undefined &&
        explicit.scriptProfiles.includes(scriptProfile) &&
        explicit.sourceSha256 === sourceSha256))
  ) {
    return {
      outcome: 'excluded',
      reason: explicit.reason,
      detail: explicit.detail,
      ...(explicit.scriptProfiles === undefined
        ? {}
        : { excludedScriptProfile: scriptProfile }),
    };
  }
  if (variant === 'sloppy')
    return { outcome: 'excluded', reason: 'non-strict-script' };
  if (variant === 'module')
    return { outcome: 'excluded', reason: 'module-goal' };
  const pathRule = Object.entries(profile.excludedPrefixes).find(
    ([, prefixes]) => prefixes.some(prefix => path.startsWith(prefix)),
  );
  if (pathRule) return { outcome: 'excluded', reason: pathRule[0] };
  const featureRule = Object.entries(profile.excludedFeatures).find(
    ([, tags]) => features.some(feature => tags.includes(feature)),
  );
  if (featureRule) return { outcome: 'excluded', reason: featureRule[0] };
  if (features.some(feature => /^Intl[.-]/u.test(feature))) {
    return { outcome: 'excluded', reason: 'intl402' };
  }
  if (features.some(feature => proposed.has(feature))) {
    return { outcome: 'excluded', reason: 'post-es2025-proposal' };
  }
  if (flags.includes('CanBlockIsTrue') || flags.includes('CanBlockIsFalse')) {
    return { outcome: 'excluded', reason: 'shared-memory-agent' };
  }
  if (locale.length || flags.includes('non-deterministic')) {
    return { outcome: 'unclassified', reason: 'locale-or-determinism-review' };
  }
  if (/\$262\s*(?:\[|\.(?!\s*global\b))/u.test(body)) {
    const review = profile.hostCapabilityReviews[`${path}#${variant}`];
    if (review?.outcome === 'unexecuted') {
      return {
        outcome: review.outcome,
        reason: review.reason,
        applicabilityDetail: review.detail,
      };
    }
    return (
      review ?? {
        outcome: 'unclassified',
        reason: 'test262-host-capability-review',
      }
    );
  }
  if (/\b(?:eval|Function)\s*\(/u.test(body)) {
    const review = profile.runtimeCompilationReviews[`${path}#${variant}`];
    if (review?.outcome === 'unexecuted') {
      return {
        outcome: review.outcome,
        applicabilityDetail: review.detail,
      };
    }
    return (
      review ?? {
        outcome: 'unclassified',
        reason: 'runtime-compilation-applicability-review',
      }
    );
  }
  if (
    variant === 'raw' &&
    !path.startsWith('test/language/comments/hashbang/') &&
    !path.startsWith('test/language/directive-prologue/')
  ) {
    return { outcome: 'unclassified', reason: 'raw-applicability-review' };
  }
  return { outcome: 'unexecuted' };
};

/** @param {string} root @param {number | undefined} scriptProfile */
const inventory = (root, scriptProfile) => {
  const catalog = readFileSync(join(root, 'features.txt'), 'utf8');
  const known = new Set();
  const proposed = new Set();
  let inProposals = false;
  for (const line of catalog.split(/\r?\n/u)) {
    // The proposal section also uses double-hash comments for links and notes.
    if (line === '## Proposed language features') inProposals = true;
    if (
      line === '## Standard language features' ||
      line === '## Test-Harness Features'
    ) {
      inProposals = false;
    }
    const feature = line.split('#')[0].trim();
    if (!feature) continue;
    known.add(feature);
    if (inProposals) proposed.add(feature);
  }
  const paths = [
    'features.txt',
    'INTERPRETING.md',
    ...filesUnder(root, 'harness'),
    ...filesUnder(root, 'test'),
  ].sort();
  const digest = sha256();
  /** @type {Entry[]} */
  const cases = [];
  for (const path of paths) {
    const bytes = readFileSync(join(root, path));
    const sourceSha256 = sha256().update(bytes).digest('hex');
    digest.update(JSON.stringify([path, sourceSha256]) + '\n');
    if (!path.startsWith('test/')) continue;
    if (basename(path).includes('_FIXTURE')) {
      cases.push({
        path,
        variant: 'fixture',
        outcome: 'excluded',
        reason: 'not-standalone',
      });
      continue;
    }
    try {
      const metadata = readMetadata(decoder.decode(bytes), known);
      const { flags, features, includes, locale, negative } = metadata;
      for (const variant of variantsFor(metadata)) {
        cases.push({
          path,
          variant,
          flags,
          features,
          includes,
          locale,
          negative,
          ...classify(
            path,
            variant,
            metadata,
            proposed,
            scriptProfile,
            sourceSha256,
          ),
        });
      }
    } catch (error) {
      cases.push({
        path,
        variant: 'unknown',
        outcome: 'unclassified',
        reason: 'metadata-review',
        detail: /** @type {Error} */ (error).message,
      });
    }
  }
  const treeHash = digest.digest('hex');
  if (treeHash !== profile.corpusTreeSha256) {
    throw Error(
      `Wrong Test262 tree for ${profile.corpusRevision}: SHA-256 ${treeHash}`,
    );
  }
  return cases;
};

/** @param {string} sta */
const defineTest262ErrorMethod = sta => {
  // The corpus inventory verifies the original file before this diagnostic runs.
  const assignment = `Test262Error.prototype.toString = function () {
  return "Test262Error: " + this.message;
};`;
  if (!sta.includes(assignment))
    throw Error('Expected pinned sta.js assignment');
  return sta.replace(
    assignment,
    `Object.defineProperty(Test262Error.prototype, "toString", {
  value: function () { return "Test262Error: " + this.message; },
  writable: true, enumerable: true, configurable: true
});`,
  );
};

/** @param {string} root @param {Entry} entry @param {string} engine @param {string[]} args @param {number} timeout @param {number | undefined} scriptProfile @param {boolean} diagnoseOwnMethod @returns {Outcome} */
const runCase = (
  root,
  entry,
  engine,
  args,
  timeout,
  scriptProfile,
  diagnoseOwnMethod,
) => {
  const raw = entry.variant === 'raw';
  const async = entry.flags?.includes('async') ?? false;
  const negative = entry.negative;
  const parseOnly = negative?.phase === 'parse';
  const harness = [];
  const source = decoder.decode(readFileSync(join(root, entry.path)));
  if (!raw && !parseOnly) {
    const includes = ['assert.js', 'sta.js'];
    if (async) includes.push('doneprintHandle.js');
    includes.push(...(entry.includes ?? []));
    try {
      for (const include of includes) {
        if (!/^(?:[\w-]+\/)*[\w.-]+\.js$/u.test(include))
          throw Error(`Invalid harness include: ${include}`);
        const source = decoder.decode(
          readFileSync(join(root, 'harness', include)),
        );
        harness.push(
          diagnoseOwnMethod && include === 'sta.js'
            ? defineTest262ErrorMethod(source)
            : source,
        );
      }
    } catch (error) {
      return {
        outcome: 'harness-error',
        detail: /** @type {Error} */ (error).message,
      };
    }
  }
  const child = spawnSync(engine, args, {
    input: JSON.stringify({
      harness,
      source: raw ? source : `"use strict";\n${source}`,
      raw,
      async,
      negativePhase: negative?.phase,
      scriptProfile,
    }),
    timeout,
    killSignal: 'SIGKILL',
    encoding: 'utf8',
  });
  if (
    child.error &&
    'code' in child.error &&
    child.error.code === 'ETIMEDOUT'
  ) {
    return { outcome: 'timed-out' };
  }
  if (child.error || child.status !== 0) {
    return {
      outcome: 'harness-error',
      detail:
        child.error?.message ||
        child.stderr.trim() ||
        `Adapter exited with ${child.signal || child.status}`,
    };
  }
  let reply;
  try {
    reply = JSON.parse(child.stdout);
  } catch {
    return {
      outcome: 'harness-error',
      detail: 'Adapter did not return one JSON reply',
    };
  }
  if (
    !reply ||
    typeof reply !== 'object' ||
    !['normal', 'throw', 'unimplemented', 'harness-error'].includes(
      reply.status,
    )
  ) {
    return { outcome: 'harness-error', detail: 'Invalid adapter status' };
  }
  if (reply.status === 'unimplemented' || reply.status === 'harness-error') {
    return { outcome: reply.status, reply };
  }
  if (
    reply.status === 'throw' &&
    (!['parse', 'runtime'].includes(reply.phase) ||
      (typeof reply.type !== 'string' &&
        !(reply.phase === 'runtime' && reply.type === null)))
  ) {
    return {
      outcome: 'harness-error',
      detail: 'Invalid exception phase or type',
      reply,
    };
  }
  if (
    !parseOnly &&
    (reply.status === 'normal' || reply.phase === 'runtime') &&
    reply.harnessEvaluated !== harness.length
  ) {
    return {
      outcome: 'harness-error',
      detail: 'Adapter did not confirm evaluation of every harness script',
      reply,
    };
  }
  const expected = negative
    ? reply.status === 'throw' &&
      reply.phase === negative.phase &&
      reply.type === negative.type
    : reply.status === 'normal';
  if (!expected) {
    return {
      outcome: 'failed',
      detail: 'Unexpected test phase, exception type, or completion',
      reply,
    };
  }
  if (async && !parseOnly && reply.asyncComplete !== true) {
    return {
      outcome: 'failed',
      detail: 'Missing Test262 async completion',
      reply,
    };
  }
  return { outcome: 'passed', reply };
};

/** @param {Entry[]} entries @param {(entry: Entry) => string[]} keys */
const countBy = (entries, keys) => {
  /** @type {Map<string, Record<string, number>>} */
  const counts = new Map();
  for (const entry of entries) {
    for (const key of keys(entry)) {
      const outcomes = counts.get(key) || {};
      outcomes[entry.outcome] = (outcomes[entry.outcome] || 0) + 1;
      counts.set(key, outcomes);
    }
  }
  return Object.fromEntries(
    [...counts.entries()].sort(([a], [b]) => a.localeCompare(b, 'en')),
  );
};

/** @param {Entry[]} entries */
const summarize = entries => ({
  outcomes: countBy(entries, () => ['all']).all || {},
  byVariant: countBy(entries, entry => [entry.variant]),
  byFeature: countBy(entries, entry =>
    entry.features?.length ? entry.features : ['(untagged)'],
  ),
  byReason: countBy(entries, entry => (entry.reason ? [entry.reason] : [])),
});

/** @param {Record<string, unknown> & { cases: Entry[] }} report @param {string} caseField */
function* jsonReport(report, caseField) {
  const { cases, ...summary } = report;
  yield JSON.stringify(summary, null, 2).slice(0, -2);
  yield `,\n  "${caseField}": [\n`;
  for (const [index, entry] of cases.entries()) {
    yield `${index ? ',\n' : ''}    ${JSON.stringify(entry)}`;
  }
  yield '\n  ]\n}\n';
}

/** @param {string} path */
const fileHash = async path => {
  const hash = sha256();
  for await (const bytes of createReadStream(path)) hash.update(bytes);
  return hash.digest('hex');
};

const main = async () => {
  const scriptProfiles = [
    '8',
    '9',
    '10',
    '11',
    '12',
    '13',
    '14',
    '15',
    '16',
    '17',
    '18',
    '19',
    '20',
    '21',
    '22',
    '23',
    '24',
    '25',
    '26',
    '27',
    '28',
    '29',
    '30',
    '31',
    '32',
    '33',
    '34',
    '35',
    '36',
    '37',
    '38',
    '39',
    '40',
    '41',
    '42',
    '43',
    '44',
    '45',
    '46',
    '47',
    '48',
    '49',
    '50',
    '51',
    '52',
    '53',
    '54',
    '55',
    '56',
    '57',
    '58',
    '59',
    '60',
    '61',
    '62',
    '63',
    '64',
    '65',
    '66',
    '67',
    '68',
    '69',
  ];
  const { values } = parseArgs({
    options: {
      corpus: { type: 'string' },
      engine: { type: 'string' },
      'engine-arg': { type: 'string', multiple: true, default: [] },
      'engine-build': { type: 'string' },
      target: { type: 'string', default: 'native' },
      shard: { type: 'string' },
      'script-profile': { type: 'string' },
      case: { type: 'string' },
      timeout: { type: 'string', default: '5000' },
      report: { type: 'string' },
      inventory: { type: 'boolean' },
      'diagnose-own-method': { type: 'boolean', default: false },
      'diagnose-own-method-all': { type: 'boolean', default: false },
    },
  });
  if (!values.corpus || (!values.inventory && !values.engine)) {
    throw Error(
      `Usage: node test262.mjs --corpus DIR (--inventory | --engine PATH) [--target native|browser] [--script-profile ${scriptProfiles.join('|')}] [--shard NAME | --case PATH#VARIANT] [--diagnose-own-method | --diagnose-own-method-all] [--report PATH]`,
    );
  }
  const scriptProfile = values['script-profile'];
  const diagnoseOwnMethodAll = values['diagnose-own-method-all'];
  if (
    diagnoseOwnMethodAll &&
    (values.inventory ||
      values.shard ||
      values.case ||
      values['diagnose-own-method'])
  ) {
    throw Error(
      'The full-selection own-method diagnostic requires an engine and a standalone --diagnose-own-method-all mode',
    );
  }
  if (
    values['diagnose-own-method'] &&
    (values.inventory || !values.engine || (!values.shard && !values.case))
  ) {
    throw Error(
      'The own-method diagnostic requires an engine and a named shard or case',
    );
  }
  const diagnoseOwnMethod =
    diagnoseOwnMethodAll || values['diagnose-own-method'];
  if (scriptProfile !== undefined && !scriptProfiles.includes(scriptProfile))
    throw Error(`Script profile must be one of ${scriptProfiles.join(', ')}`);
  if (
    [
      '44',
      '45',
      '46',
      '47',
      '48',
      '49',
      '51',
      '59',
      '60',
      '61',
      '63',
      '64',
      '65',
      '66',
      '67',
      '68',
      '69',
    ].includes(scriptProfile ?? '') &&
    values.target !== 'native'
  )
    throw Error(
      `Script profile ${scriptProfile} requires the native development adapter`,
    );
  const timeout = Number(values.timeout);
  if (!Number.isInteger(timeout) || timeout <= 0)
    throw Error('Timeout must be a positive integer in milliseconds');
  if (values.target !== 'native' && values.target !== 'browser')
    throw Error('Unknown target');
  if (
    values.target === 'browser' &&
    !values.inventory &&
    !values['engine-build']
  ) {
    throw Error(
      'Browser adapter runs must name the PigIron engine build with --engine-build',
    );
  }
  if (values.shard && values.case)
    throw Error('Choose a shard or a single case');
  if (values.inventory && (values.engine || values.shard || values.case))
    throw Error('Inventory mode does not execute tests');
  const cases = inventory(
    values.corpus,
    scriptProfile === undefined ? undefined : Number(scriptProfile),
  );
  const ids = values.shard
    ? developmentShard(values.shard, cases)
    : values.case
      ? [values.case]
      : undefined;
  if (values.shard && !Array.isArray(ids))
    throw Error(`Unknown development shard: ${values.shard}`);
  /** @param {Entry} entry */
  const id = entry => `${entry.path}#${entry.variant}`;
  const selected = cases.filter(entry => entry.outcome === 'unexecuted');
  if (ids) {
    const selectedIds = new Set(selected.map(id));
    if (values.shard) {
      // Reviewed shard inventories can contain cases outside an explicit Script profile.
      for (const entry of cases) {
        if (entry.excludedScriptProfile !== undefined)
          selectedIds.add(id(entry));
      }
    }
    for (const name of ids) {
      if (!selectedIds.has(name))
        throw Error(`Case is absent or requires review: ${name}`);
    }
  }
  const requested = ids && new Set(ids);
  const scope = requested
    ? selected.filter(entry => requested.has(id(entry)))
    : selected;
  const engine = values.engine ? resolve(values.engine) : undefined;
  const engineHash = engine ? await fileHash(engine) : undefined;
  if (engine) {
    for (const entry of scope) {
      Object.assign(
        entry,
        runCase(
          values.corpus,
          entry,
          engine,
          values['engine-arg'] ?? [],
          timeout,
          scriptProfile === undefined ? undefined : Number(scriptProfile),
          diagnoseOwnMethod,
        ),
      );
    }
  }
  const targetConformant =
    !diagnoseOwnMethod &&
    scriptProfile !== '68' &&
    scriptProfile !== '69' &&
    profile.exclusionLedgerReviewed &&
    engine &&
    !ids &&
    cases.every(
      entry => entry.outcome === 'passed' || entry.outcome === 'excluded',
    );
  const report = {
    corpusRevision: profile.corpusRevision,
    corpusTreeSha256: profile.corpusTreeSha256,
    selectorSha256: sha256()
      .update(readFileSync(runnerPath))
      .update(profileBytes)
      .digest('hex'),
    language: profile.language,
    lockdown: profile.lockdown,
    target: values.target,
    host: { platform: process.platform, architecture: process.arch },
    adapter: engine
      ? { path: engine, sha256: engineHash, args: values['engine-arg'] }
      : null,
    scriptProfile:
      scriptProfile === undefined ? (engine ? 8 : null) : Number(scriptProfile),
    engineBuild: values['engine-build'] || engineHash || null,
    exclusionLedgerReviewed: profile.exclusionLedgerReviewed,
    targetConformant: !!targetConformant,
    shard: values.shard || (values.case ? 'single-case' : null),
    timeoutMs: timeout,
    ...(diagnoseOwnMethod
      ? { diagnostic: 'sta.js own Test262Error.prototype.toString' }
      : { release: summarize(cases) }),
    ...(diagnoseOwnMethodAll ? { diagnosticScope: 'all-selected' } : {}),
    executionScope: summarize(scope),
    cases: diagnoseOwnMethod ? scope : cases,
  };
  const output = values.report
    ? createWriteStream(values.report)
    : process.stdout;
  await pipeline(
    Readable.from(
      jsonReport(report, diagnoseOwnMethod ? 'diagnosticCases' : 'cases'),
    ),
    output,
  );
  const counts = report.executionScope.outcomes;
  if (values.report) {
    console.error(
      `${diagnoseOwnMethod ? 'Own-method diagnostic: ' : ''}${values.inventory ? 'Inventory' : values.shard || values.case || (diagnoseOwnMethodAll ? 'All selected variants' : 'Release scope')} ${JSON.stringify(counts)}`,
    );
    if (profile.exclusionLedgerReviewed === false)
      console.error('Exclusion ledger review is pending.');
  }
  if (
    engine &&
    (scope.some(entry => entry.outcome !== 'passed') ||
      (!diagnoseOwnMethod && !ids && !targetConformant))
  ) {
    process.exitCode = 1;
  }
};

main().catch(error => {
  console.error(error.message);
  process.exitCode = 2;
});
