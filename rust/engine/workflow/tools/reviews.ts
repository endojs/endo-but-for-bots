// Review stamps: when an authored record has fallen behind what it is linked to.
//
// Code is locked by hash against its node, so the tool knows when code is behind the spec.
// Decision records, upstream records and holes are not hashed into any lock; what keeps them
// true is review. For each typed link from a record to another item, spec/reviews.json holds the
// hash of the target's normative content as of the record's last review:
//
//   a decision's or an upstream record's `affects`, a hole's `about` and `applied`
//                     → a requirement: the hash of its text, as the lock hashes it per requirement
//                       (from its bold ID to the next requirement or heading; not its position);
//                       a constraint's requirement: the hash of its text
//                     → a bare node id: the node's hash, as the lock has it (its normative text:
//                       everything but `## Open questions`); a bare constraint id: the
//                       constraint's file
//   a decision's `sources: [upstream:<id>]`
//                     → the upstream record's source, cited lines, their sha256 and its summary
//                       (the text under the frontmatter); not its id, section heading or `affects`
//
// A link whose target's hash differs from its stamp is `suspect` until someone reviews the record
// (`review <id> --by <role> --reason <text>`): reads it against its targets, rewrites it if it
// no longer holds, and stamps it again. A link with no stamp is "never reviewed". Only records that
// stand are checked: a resolved hole, a superseded or withdrawn decision and a withdrawn upstream
// record describe the past. `review --baseline` stamps every link of a standing record that has no
// stamp yet, for a project adopting the stamps, and never touches a suspect one.
//
// Records that no longer stand: a decision may be `status: superseded` with `superseded-by:
// <decision id>`, which must resolve, or `status: withdrawn`; an upstream record may be `status:
// withdrawn`. Such a record may have empty `affects`, is left out of coverage and `impact`, and a
// link to it from what stands (a decision's `sources`, a node's `## Decisions` line naming it in
// backticks) is reported.
//
// Nothing here changes a unit's state or touches a lock; `lock` only prints the warnings of
// lockReviewWarnings. Nothing here names a target.

import * as fs from 'node:fs';
import * as path from 'node:path';
import {
  type BehaviourNode,
  type DecisionRecord,
  type HoleRecord,
  type Issue,
  type RunResult,
  type Spec,
  type UpstreamRecord,
  cmp,
  firstLine,
  fmtIssue,
  isPlainObject,
  normaliseText,
  pad,
  plural,
  sha256,
  splitLines,
} from './specgraph.ts';

/** The tool-written file of review stamps, relative to the spec root. */
export const REVIEWS_FILE = 'spec/reviews.json';

/** Exit status of `suspect` when a link is suspect; with --strict, when links were never reviewed (and none is suspect). */
export const SUSPECT_EXIT = 3;
export const NEVER_REVIEWED_EXIT = 4;

/** How many suspect links `status` prints before "and N more: run suspect". */
const STATUS_CAP = 10;

// ---------------------------------------------------------------------------
// Records that stand

type AnyRecord = DecisionRecord | UpstreamRecord | HoleRecord;

/** Whether a record still stands: not a resolved hole, a superseded or withdrawn decision, or a withdrawn upstream record. */
export function isStanding(rec: AnyRecord): boolean {
  if ('class' in rec) return rec.status !== 'resolved';
  if ('withdrawn' in rec) return !rec.withdrawn;
  return rec.status !== 'superseded' && rec.status !== 'withdrawn';
}

/** Why a record does not stand, in a few words ('' when it does). */
function notStandingWhy(rec: AnyRecord): string {
  if (isStanding(rec)) return '';
  if ('class' in rec) return 'resolved';
  if ('withdrawn' in rec) return 'withdrawn';
  return rec.status === 'superseded' ? `superseded by ${rec.supersededBy}` : 'withdrawn';
}

/**
 * The graph's checks of records that no longer stand: a superseded decision's successor must be a
 * decision (an error), and should stand itself; a standing decision's `sources` and a node's
 * `## Decisions` lines should not name a record that does not (warnings).
 */
export function standingIssues(g: Pick<Spec, 'root' | 'nodes' | 'decisions' | 'upstream'>): { errors: Issue[]; warnings: Issue[] } {
  const errors: Issue[] = [];
  const warnings: Issue[] = [];
  for (const d of g.decisions.values()) {
    if (d.status !== 'superseded' || d.supersededBy === '') continue;
    const next = g.decisions.get(d.supersededBy);
    if (d.supersededBy === d.id) errors.push({ file: d.file, line: 1, message: `'superseded-by' names the record itself` });
    else if (next === undefined) errors.push({ file: d.file, line: 1, message: `'superseded-by' names '${d.supersededBy}', which is not a decision record` });
    else if (!isStanding(next)) warnings.push({ file: d.file, line: 1, message: `decision ${d.id} is superseded by ${next.id}, which is ${notStandingWhy(next)} itself: name the record that stands` });
  }
  for (const d of g.decisions.values()) {
    if (!isStanding(d)) continue;
    for (const src of d.sources) {
      const up = /^upstream:(.+)$/.exec(src) === null ? undefined : g.upstream.get(src.slice('upstream:'.length));
      if (up !== undefined && !isStanding(up)) warnings.push({ file: d.file, line: 1, message: `'sources' names ${src}, which is withdrawn: drop it, or name the record that stands` });
    }
  }
  for (const n of g.nodes.values()) {
    const sec = n.sections.find((s) => s.name === 'Decisions');
    if (sec === undefined) continue;
    splitLines(sec.text).forEach((l, i) => {
      for (const m of l.matchAll(/`([^`\s]+)`/g)) {
        const id = m[1] ?? '';
        const rec = g.decisions.get(id) ?? g.upstream.get(id);
        if (rec !== undefined && !isStanding(rec)) {
          const next = 'supersededBy' in rec && rec.supersededBy !== '' ? `: name ${rec.supersededBy} instead` : ': drop the line, or name the record that stands';
          warnings.push({ file: n.file, line: sec.line + i, message: `## Decisions names ${id}, which is ${notStandingWhy(rec)}${next}` });
        }
      }
    });
  }
  return { errors, warnings };
}

// ---------------------------------------------------------------------------
// Links and the hashes of their targets

export type RecordKind = 'decision' | 'upstream' | 'hole';
export type LinkField = 'affects' | 'about' | 'applied' | 'sources';

/** One typed link from an authored record to the item it is about. */
export interface Link {
  record: string;
  kind: RecordKind;
  file: string;
  field: LinkField;
  /** The target as the record writes it: a requirement ID, a node or constraint id, or `upstream:<id>`; the key of its stamp. */
  target: string;
  /** Whether the record stands (only those links are checked). */
  standing: boolean;
}

/** A record by id, with its kind. */
function recordOf(spec: Spec, id: string): { kind: RecordKind; rec: AnyRecord } | null {
  const d = spec.decisions.get(id);
  if (d !== undefined) return { kind: 'decision', rec: d };
  const u = spec.upstream.get(id);
  if (u !== undefined) return { kind: 'upstream', rec: u };
  const h = spec.holes.get(id);
  if (h !== undefined) return { kind: 'hole', rec: h };
  return null;
}

/** The links of one record, in the order its frontmatter writes them. `sources` entries that are not `upstream:<record>` are not links (nothing resolves them). */
function linksOf(spec: Spec, kind: RecordKind, rec: AnyRecord): Link[] {
  const fields: [LinkField, string[]][] =
    'class' in rec ? [['about', rec.about], ['applied', rec.applied]]
    : 'withdrawn' in rec ? [['affects', rec.affects]]
    : [['affects', rec.affects], ['sources', rec.sources.filter((s) => /^upstream:/.test(s) && spec.upstream.has(s.slice('upstream:'.length)))]];
  const out: Link[] = [];
  const seen = new Set<string>();
  const standing = isStanding(rec);
  for (const [field, targets] of fields) {
    for (const target of targets) {
      if (seen.has(`${field}\0${target}`)) continue;
      seen.add(`${field}\0${target}`);
      out.push({ record: rec.id, kind, file: rec.file, field, target, standing });
    }
  }
  return out;
}

/** Every link of every record, records sorted by kind then id. */
export function allLinks(spec: Spec): Link[] {
  const out: Link[] = [];
  const by = <T extends AnyRecord>(m: Map<string, T>): T[] => [...m.values()].sort((a, b) => cmp(a.id, b.id));
  for (const d of by(spec.decisions)) out.push(...linksOf(spec, 'decision', d));
  for (const u of by(spec.upstream)) out.push(...linksOf(spec, 'upstream', u));
  for (const h of by(spec.holes)) out.push(...linksOf(spec, 'hole', h));
  return out;
}

/** A file's text under its frontmatter (the whole text when it has none). */
function body(spec: Spec, file: string): string[] {
  let lines: string[];
  try {
    lines = splitLines(fs.readFileSync(path.join(spec.root, file), 'utf8'));
  } catch {
    return [];
  }
  if (lines[0]?.trim() !== '---') return lines;
  const close = lines.findIndex((l, i) => i > 0 && l.trim() === '---');
  return close < 0 ? [] : lines.slice(close + 1);
}

/** The `# Title` of a node or constraint. */
function titleOf(spec: Spec, file: string): string {
  for (const l of body(spec, file)) {
    const m = /^#[ \t]+(.*\S)\s*$/.exec(l);
    if (m) return m[1] ?? '';
  }
  return '';
}

/** What a link's target is now: its normative hash and the first line of its text. */
export interface TargetNow {
  hash: string;
  text: string;
}

const targetCache = new WeakMap<Spec, Map<string, TargetNow | null>>();

/** The target of a link as it stands (see the head of this file for what each kind's hash covers); null when it does not resolve (a graph error). */
export function targetNow(spec: Spec, target: string): TargetNow | null {
  let cache = targetCache.get(spec);
  if (cache === undefined) {
    cache = new Map();
    targetCache.set(spec, cache);
  }
  if (cache.has(target)) return cache.get(target) ?? null;
  const v = computeTarget(spec, target);
  cache.set(target, v);
  return v;
}

function computeTarget(spec: Spec, target: string): TargetNow | null {
  const up = /^upstream:(.+)$/.exec(target);
  if (up !== null) {
    const u = spec.upstream.get(up[1] ?? '');
    if (u === undefined) return null;
    const summary = normaliseText(body(spec, u.file));
    const lines = u.lines === null ? '' : `${u.lines.from}-${u.lines.to}`;
    return { hash: sha256(JSON.stringify({ source: u.source, lines, sha256: u.sha256, summary })), text: u.title };
  }
  const r = spec.requirements.get(target);
  if (r !== undefined) {
    const owner: BehaviourNode | undefined = r.ownerKind === 'behaviour' ? spec.nodes.get(r.owner) : undefined;
    return { hash: owner?.requirementHashes[r.id] ?? sha256(r.text), text: r.text };
  }
  const doc = spec.nodes.get(target) ?? spec.constraints.get(target);
  if (doc !== undefined) return { hash: doc.hash, text: titleOf(spec, doc.file) };
  return null;
}

// ---------------------------------------------------------------------------
// spec/reviews.json

/** Who stamped, why and when. */
export interface Stamp {
  by: string;
  reason: string;
  at: string;
}

/** A record's stamps: the hash of each link's target as of its last review, and that review. */
export interface RecordReview {
  /** Link target (as the record writes it) → the hash of its normative content when reviewed. */
  links: Record<string, string>;
  /** The last `review <id>` of the record. */
  review?: Stamp;
  /** The last `review --baseline` that stamped a link of the record. */
  baseline?: Stamp;
}

export interface Reviews {
  version: 1;
  /** Record id → its stamps. */
  records: Record<string, RecordReview>;
}

const emptyReviews = (): Reviews => ({ version: 1, records: {} });

const isStamp = (v: unknown): v is Stamp => isPlainObject(v) && typeof v['by'] === 'string' && typeof v['reason'] === 'string' && typeof v['at'] === 'string';

/** spec/reviews.json; an empty set when it does not exist; an error when it is not what the tool writes. */
export function readReviews(root: string): Reviews | { error: string } {
  const abs = path.join(root, REVIEWS_FILE);
  if (!fs.existsSync(abs)) return emptyReviews();
  let v: unknown;
  try {
    v = JSON.parse(fs.readFileSync(abs, 'utf8'));
  } catch (e) {
    return { error: `not valid JSON: ${e instanceof Error ? e.message : String(e)}` };
  }
  const bad = (why: string): { error: string } => ({ error: `${why} (the file is written by the review command; restore it from version control)` });
  if (!isPlainObject(v) || v['version'] !== 1 || !isPlainObject(v['records'])) return bad('must be { "version": 1, "records": { "<record id>": { "links": { ... } } } }');
  const records: Record<string, RecordReview> = {};
  for (const [id, e] of Object.entries(v['records'])) {
    if (!isPlainObject(e) || !isPlainObject(e['links'])) return bad(`record '${id}' must have "links"`);
    const links: Record<string, string> = {};
    for (const [k, h] of Object.entries(e['links'])) {
      if (typeof h !== 'string' || !/^[0-9a-f]{64}$/.test(h)) return bad(`record '${id}': the stamp of '${k}' is not a sha256`);
      links[k] = h;
    }
    const r: RecordReview = { links };
    for (const k of ['review', 'baseline'] as const) {
      const s = e[k];
      if (s === undefined) continue;
      if (!isStamp(s)) return bad(`record '${id}': "${k}" must be { "by", "reason", "at" }`);
      r[k] = { by: s.by, reason: s.reason, at: s.at };
    }
    records[id] = r;
  }
  return { version: 1, records };
}

/** Write spec/reviews.json: keys sorted, so that a change reads as a small diff; atomically. */
function writeReviews(root: string, r: Reviews): void {
  const records: Record<string, RecordReview> = {};
  for (const id of Object.keys(r.records).sort(cmp)) {
    const e = r.records[id];
    if (e === undefined) continue;
    const links: Record<string, string> = {};
    for (const k of Object.keys(e.links).sort(cmp)) links[k] = e.links[k] ?? '';
    records[id] = { links, ...(e.review !== undefined ? { review: e.review } : {}), ...(e.baseline !== undefined ? { baseline: e.baseline } : {}) };
  }
  const abs = path.join(root, REVIEWS_FILE);
  const tmp = `${abs}.tmp-${process.pid}`;
  fs.writeFileSync(tmp, JSON.stringify({ version: 1, records }, null, 2) + '\n');
  fs.renameSync(tmp, abs);
}

// ---------------------------------------------------------------------------
// The state of every link

export interface SuspectLink extends Link {
  stamped: string;
  current: string;
  /** The first line of the target's text as it stands. */
  now: string;
  /** The record's last review (or baseline), if any. */
  reviewed: Stamp | null;
}

export interface ReviewState {
  /** Links of standing records whose target resolves. */
  links: Link[];
  suspect: SuspectLink[];
  neverReviewed: Link[];
  /** Links whose target does not resolve (each a graph error status reports). */
  unresolved: Link[];
  /** Records that do not stand, whose links are not checked. */
  notStanding: number;
  /** Records spec/reviews.json holds stamps of that no longer exist. */
  orphans: string[];
}

export function reviewState(spec: Spec, reviews: Reviews): ReviewState {
  const st: ReviewState = { links: [], suspect: [], neverReviewed: [], unresolved: [], notStanding: 0, orphans: [] };
  const recIds = new Set<string>();
  for (const m of [spec.decisions, spec.upstream, spec.holes] as Map<string, AnyRecord>[]) {
    for (const r of m.values()) {
      recIds.add(r.id);
      if (!isStanding(r)) st.notStanding++;
    }
  }
  st.orphans = Object.keys(reviews.records).filter((id) => !recIds.has(id)).sort(cmp);
  for (const l of allLinks(spec)) {
    if (!l.standing) continue;
    const now = targetNow(spec, l.target);
    if (now === null) {
      st.unresolved.push(l);
      continue;
    }
    st.links.push(l);
    const entry = reviews.records[l.record];
    const stamped = entry?.links[l.target];
    if (stamped === undefined) st.neverReviewed.push(l);
    else if (stamped !== now.hash) {
      st.suspect.push({ ...l, stamped, current: now.hash, now: firstLine(now.text), reviewed: entry?.review ?? entry?.baseline ?? null });
    }
  }
  return st;
}

/** The one summary line. */
const summaryLine = (st: ReviewState): string => `reviews: ${plural(st.links.length, 'link')}, ${st.suspect.length} suspect, ${st.neverReviewed.length} never reviewed`;

/** One suspect link as a status warning. */
const suspectIssue = (l: SuspectLink): Issue => ({ file: l.file, line: 0, message: `suspect: ${l.kind} ${l.record}: ${l.field} ${l.target} changed since the record was reviewed (run suspect)` });

/** What `status` adds: the summary line, a warning per suspect link (capped), the fields of --json, or the reason spec/reviews.json cannot be read. */
export function reviewStatus(spec: Spec): { line: string; warnings: Issue[]; json: Record<string, unknown> } | { error: Issue } {
  const reviews = readReviews(spec.root);
  if ('error' in reviews) return { error: { file: REVIEWS_FILE, line: 0, message: reviews.error } };
  const st = reviewState(spec, reviews);
  const warnings = st.suspect.slice(0, STATUS_CAP).map(suspectIssue);
  if (st.suspect.length > STATUS_CAP) warnings.push({ file: REVIEWS_FILE, line: 0, message: `and ${st.suspect.length - STATUS_CAP} more: run suspect` });
  return { line: summaryLine(st), warnings, json: { links: st.links.length, suspect: st.suspect.length, neverReviewed: st.neverReviewed.length } };
}

/**
 * What `lock <unit>` warns about: every suspect link whose target is the unit's node or one of
 * its requirements, one line each (never a refusal: a lock is not a review). Nothing when
 * spec/reviews.json cannot be read (status reports that).
 */
export function lockReviewWarnings(spec: Spec, unit: string, requirementIds: readonly string[]): string[] {
  const reviews = readReviews(spec.root);
  if ('error' in reviews) return [];
  const targets = new Set<string>([unit, ...requirementIds]);
  return reviewState(spec, reviews)
    .suspect.filter((l) => targets.has(l.target))
    .map((l) => `suspect: ${l.kind} ${l.record}: ${l.field} ${l.target} changed since the record was reviewed; read the record against it, then review it (run suspect)`);
}

// ---------------------------------------------------------------------------
// The commands: suspect, review

const day = (s: Stamp | null): string => (s === null ? 'never' : `by ${s.by}, ${s.at.slice(0, 10)}: "${firstLine(s.reason, 60)}"`);

function suspectCommand(spec: Spec, args: string[], flags: ReadonlySet<string>, json: boolean): RunResult {
  if (args.length > 0) return { code: 2, stdout: '', stderr: 'usage: specgraph suspect [--strict]\n' };
  const reviews = readReviews(spec.root);
  if ('error' in reviews) return { code: 1, stdout: '', stderr: `${fmtIssue('error', { file: REVIEWS_FILE, line: 0, message: reviews.error })}\n` };
  const st = reviewState(spec, reviews);
  const strict = flags.has('--strict');
  const code = st.suspect.length > 0 ? SUSPECT_EXIT : strict && st.neverReviewed.length > 0 ? NEVER_REVIEWED_EXIT : 0;
  if (json) {
    const strip = ({ standing: _s, ...l }: Link): Omit<Link, 'standing'> => l;
    return {
      code,
      stdout: JSON.stringify({
        links: st.links.length,
        suspect: st.suspect.map((l) => ({ ...strip(l), stamped: l.stamped, current: l.current, now: l.now, reviewed: l.reviewed })),
        neverReviewed: st.neverReviewed.map(strip),
        unresolved: st.unresolved.map(strip),
        notStanding: st.notStanding,
        orphans: st.orphans,
        errors: spec.errors,
      }, null, 2) + '\n',
      stderr: '',
    };
  }
  const out: string[] = [summaryLine(st)];
  if (st.suspect.length > 0) {
    out.push('', `suspect (${st.suspect.length}): the target changed since the record was last reviewed`);
    let last = '';
    for (const l of st.suspect) {
      if (l.record !== last) out.push(`  ${l.kind} ${l.record}  (${l.file}; reviewed ${day(l.reviewed)})`);
      last = l.record;
      out.push(`    ${pad(l.field, 8)} ${l.target}: changed since reviewed`, `      now: ${l.now}`);
    }
  }
  if (st.neverReviewed.length > 0) {
    out.push('', `never reviewed (${st.neverReviewed.length})${strict ? '' : ': not a failure without --strict'}`);
    const byRecord = new Map<string, Link[]>();
    for (const l of st.neverReviewed) byRecord.set(l.record, [...(byRecord.get(l.record) ?? []), l]);
    for (const ls of byRecord.values()) {
      const f = ls[0];
      if (f === undefined) continue;
      const fields = [...new Set(ls.map((l) => l.field))].map((fd) => `${fd} ${ls.filter((l) => l.field === fd).map((l) => l.target).join(', ')}`);
      out.push(`  ${f.kind} ${f.record}: ${fields.join('; ')}`);
    }
  }
  if (st.unresolved.length > 0) out.push('', `not checked: ${plural(st.unresolved.length, 'link')} whose target does not exist (graph errors: see status)`);
  if (st.notStanding > 0) out.push(`not checked: the links of ${plural(st.notStanding, 'record')} that no longer stand (resolved holes; superseded or withdrawn records)`);
  if (st.orphans.length > 0) out.push(`note: ${REVIEWS_FILE} holds stamps of ${plural(st.orphans.length, 'record')} that no longer exist${st.orphans.length <= 5 ? ` (${st.orphans.join(', ')})` : ''}; review --baseline drops them`);
  if (spec.errors.length > 0) out.push(`note: the spec graph has ${plural(spec.errors.length, 'error')}; see status`);
  if (st.suspect.length > 0) {
    out.push('', 'next: bring each record up to date with its targets (rewrite it where it no longer holds), then: review <record-id> --by <role> --reason "<what was checked>"');
  } else if (st.neverReviewed.length > 0 && Object.keys(reviews.records).length === 0) {
    out.push('', 'next: no record has been reviewed yet; to adopt the stamps as they stand: review --baseline --by <role> --reason "<text>"');
  }
  return { code, stdout: out.join('\n') + '\n', stderr: '' };
}

function reviewCommand_(spec: Spec, args: string[], flags: ReadonlySet<string>, options: ReadonlyMap<string, string>, json: boolean): RunResult {
  const use = 'usage: specgraph review <record-id>... --by <role> --reason "<text>" | review --baseline --by <role> --reason "<text>"\n';
  const by = (options.get('--by') ?? '').trim();
  const reason = (options.get('--reason') ?? '').trim();
  const baseline = flags.has('--baseline');
  if (by === '' || reason === '' || /[\r\n]/.test(by + reason)) return { code: 2, stdout: '', stderr: `review: --by <role> and --reason "<text>" are required, each one line\n${use}` };
  if (baseline === (args.length > 0)) return { code: 2, stdout: '', stderr: `review: name the records to review, or --baseline alone (there is no form that reviews every record)\n${use}` };
  const reviews = readReviews(spec.root);
  if ('error' in reviews) return { code: 1, stdout: '', stderr: `${fmtIssue('error', { file: REVIEWS_FILE, line: 0, message: reviews.error })}\n` };
  const stamp: Stamp = { by, reason, at: new Date().toISOString() };
  const before = reviewState(spec, reviews);
  const out: string[] = [];

  if (baseline) {
    let stamped = 0;
    const touched = new Set<string>();
    for (const l of before.neverReviewed) {
      const now = targetNow(spec, l.target);
      if (now === null) continue;
      const e = reviews.records[l.record] ?? { links: {} };
      e.links[l.target] = now.hash;
      e.baseline = stamp;
      reviews.records[l.record] = e;
      stamped++;
      touched.add(l.record);
    }
    for (const id of before.orphans) delete reviews.records[id];
    if (stamped > 0 || before.orphans.length > 0) writeReviews(spec.root, reviews);
    const res = { stamped, records: touched.size, suspectLeft: before.suspect.length, orphansDropped: before.orphans };
    if (json) return { code: 0, stdout: JSON.stringify(res, null, 2) + '\n', stderr: '' };
    out.push(`review --baseline: stamped ${plural(stamped, 'link')} never reviewed, of ${plural(touched.size, 'record')}`);
    if (before.suspect.length > 0) out.push(`  left as they are: ${plural(before.suspect.length, 'suspect link')} (a baseline never clears one: run suspect, then review each record)`);
    if (before.orphans.length > 0) out.push(`  dropped the stamps of ${plural(before.orphans.length, 'record')} that no longer exist`);
    if (before.unresolved.length > 0) out.push(`  not stamped: ${plural(before.unresolved.length, 'link')} whose target does not exist (graph errors: see status)`);
    return { code: 0, stdout: out.join('\n') + '\n', stderr: '' };
  }

  // review <id>...: every id first, so that a refusal changes nothing.
  const refusals: string[] = [];
  const plans: { id: string; kind: RecordKind; rec: AnyRecord; links: Link[] }[] = [];
  for (const id of [...new Set(args)]) {
    const r = recordOf(spec, id);
    if (r === null) {
      refusals.push(`'${id}' is not a decision, upstream record or hole`);
      continue;
    }
    const links = linksOf(spec, r.kind, r.rec);
    const dangling = links.filter((l) => targetNow(spec, l.target) === null).map((l) => `${l.field} ${l.target}`);
    if (dangling.length > 0) refusals.push(`${id}: ${dangling.join(', ')} ${dangling.length === 1 ? 'does' : 'do'} not exist; correct the record first`);
    else plans.push({ id, ...r, links });
  }
  if (refusals.length > 0) return { code: 1, stdout: '', stderr: refusals.map((r) => `review: ${r}`).join('\n') + '\nreview: nothing was stamped\n' };
  const results = [];
  for (const p of plans) {
    const prev = reviews.records[p.id];
    const links: Record<string, string> = {};
    let cleared = 0;
    let first = 0;
    for (const l of p.links) {
      const h = targetNow(spec, l.target)?.hash ?? '';
      const old = prev?.links[l.target];
      if (old === undefined) first++;
      else if (old !== h) cleared++;
      links[l.target] = h;
    }
    reviews.records[p.id] = { links, review: stamp, ...(prev?.baseline !== undefined ? { baseline: prev.baseline } : {}) };
    results.push({ record: p.id, kind: p.kind, links: p.links.length, suspectCleared: cleared, firstStamped: first, standing: isStanding(p.rec) });
  }
  writeReviews(spec.root, reviews);
  if (json) return { code: 0, stdout: JSON.stringify({ reviewed: results, by, reason, at: stamp.at }, null, 2) + '\n', stderr: '' };
  for (const r of results) {
    const what = [r.suspectCleared > 0 ? `${r.suspectCleared} suspect cleared` : '', r.firstStamped > 0 ? `${r.firstStamped} stamped for the first time` : ''].filter((x) => x !== '');
    out.push(`review ${r.kind} ${r.record}: ${plural(r.links, 'link')} stamped${what.length > 0 ? ` (${what.join(', ')})` : ''}, by ${by}: ${firstLine(reason, 80)}`);
    if (!r.standing) out.push(`  note: ${r.record} no longer stands; its links are not checked`);
  }
  return { code: 0, stdout: out.join('\n') + '\n', stderr: '' };
}

/** `suspect [--strict]` and `review <id>... | --baseline` (both `--by <role> --reason <text>`). */
export function reviewCommand(cmd: 'suspect' | 'review', spec: Spec, args: string[], flags: ReadonlySet<string>, options: ReadonlyMap<string, string>, json: boolean): RunResult {
  return cmd === 'suspect' ? suspectCommand(spec, args, flags, json) : reviewCommand_(spec, args, flags, options, json);
}
