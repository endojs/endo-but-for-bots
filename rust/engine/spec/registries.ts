import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

import {
  type Issue,
  type RunResult,
  type Spec,
  parseFrontmatter,
} from '../.specgraph/workflow/tools/specgraph.ts';

type Citation = { id: string; line: number };

// Keep the declaration line so a reverse trace points back to the editable list.
export function readRegistries(spec: Spec) {
  const files = new Map<string, Citation[]>();
  const errors: Issue[] = [];
  const directory = join(spec.root, 'spec/registries');
  const entries = existsSync(directory) ? readdirSync(directory, { withFileTypes: true }) : [];
  for (const entry of entries) {
    if (!entry.isFile() || !entry.name.endsWith('.md')) continue;
    const file = 'spec/registries/' + entry.name;
    const lines = readFileSync(join(spec.root, file), 'utf8').split(/\r?\n/);
    const before = errors.length;
    const { fm, end } = parseFrontmatter(lines, file, errors);
    if (errors.length !== before) continue;
    const ids = fm.get('affects');
    const citations: Citation[] = [];
    const seen = new Set<string>();
    function error(line: number, message: string) {
      errors.push({ file, line, message });
    }
    let inAffects = false;
    for (let i = 1; i < end - 1; i += 1) {
      const text = (lines[i] ?? '').replace(/(^|\s)#.*$/, '').trimEnd();
      if (/^\S/.test(text)) inAffects = text === 'affects:';
      if (!inAffects) continue;
      const id = /^  - (\S+)$/.exec(text)?.[1];
      if (!id) continue;
      if (seen.has(id)) error(i + 1, 'duplicate requirement ' + id);
      if (!spec.requirements.has(id)) error(i + 1, 'unknown requirement ' + id);
      seen.add(id);
      citations.push({ id, line: i + 1 });
    }
    if (!Array.isArray(ids) || !ids.length || ids.length !== citations.length ||
        ids.some((id, i) => id !== citations[i]?.id)) {
      error(2, 'expected a nonempty affects block list with one requirement ID per line');
      continue;
    }
    for (let i = end; i < lines.length; i += 1) {
      for (const id of lines[i]?.match(/\bIH-(?:[A-Z0-9]+-)+\d+\b/g) ?? []) {
        if (!seen.has(id)) error(i + 1, id + ' missing from affects');
      }
    }
    if (errors.length === before) files.set(file, citations);
  }

  // Links in a node's examples may span several requirements. Only a link
  // inside a requirement itself establishes a specific reverse obligation.
  const links = (text: string) => Array.from(
    text.matchAll(/\]\(\.\.\/(registries\/[^#)\s]+\.md)(?=[#)])/g), match => 'spec/' + match[1],
  );
  for (const node of spec.nodes.values()) {
    for (const section of node.sections) {
      for (const file of new Set(links(section.text))) {
        if (!files.has(file) && !errors.some(issue => issue.file === file)) {
          errors.push({ file: node.file, line: section.line, message: 'missing registry ' + file });
        }
      }
    }
    for (const req of node.requirements) {
      for (const file of new Set(links(req.text))) {
        const citations = files.get(file);
        if (citations && !citations.some(citation => citation.id === req.id)) {
          errors.push({ file, line: 2, message: 'affects must include referring requirement ' + req.id });
          files.delete(file);
        }
      }
    }
  }
  return { files, errors };
}

export function registryDoctor(spec: Spec, result: RunResult, json: boolean): RunResult {
  const { errors } = readRegistries(spec);
  if (!errors.length) return result;
  const failures = errors.map(({ file, line, message }) => ({
    status: 'fail', message: `${file}:${line}: ${message}`,
  }));
  if (json) {
    const report = JSON.parse(result.stdout);
    report.ok = false;
    report.checks.push(...failures);
    return { ...result, code: 1, stdout: JSON.stringify(report, null, 2) + '\n' };
  }
  const failed = failures.length + (result.stdout.match(/^FAIL  /gm)?.length ?? 0);
  const notes = result.stdout.match(/^note  /gm)?.length ?? 0;
  const summary = `doctor: ${failed} failed` + (notes ? `, ${notes} ${notes === 1 ? 'note' : 'notes'}` : '');
  const stdout = result.stdout.replace(/^doctor: (?:all checks passed|\d+ failed).*$/m,
    () => [...failures.map(entry => 'FAIL  ' + entry.message), summary].join('\n'));
  return { ...result, code: 1, stdout };
}

export function registryTrace(spec: Spec, file: string, line: number | null, json: boolean): RunResult {
  const { files, errors } = readRegistries(spec);
  const citations = files.get(file);
  if (!citations) {
    const issues = errors.filter(issue => issue.file === file);
    const stderr = issues.map(issue => `${file}:${issue.line}: ${issue.message}\n`).join('');
    return { code: 1, stdout: '', stderr: stderr || 'unknown registry: ' + file + '\n' };
  }
  const selected = citations.find(entry => entry.line === line);
  const ids = (selected ? [selected] : citations).map(citation => {
    const req = spec.requirements.get(citation.id)!;
    return {
      id: req.id, known: true, text: req.text, owner: req.owner,
      where: `${req.file}:${req.line}`, lines: [citation.line],
    };
  });
  const stdout = json ? JSON.stringify({ file, line, ids }, null, 2) : [
    `${file}${line === null ? '' : ':' + line}: ${ids.length} requirement ID(s)`,
    ...ids.map(item => `  ${item.id}  (line ${item.lines[0]}; ${item.owner}, ${item.where})\n    ${item.text}`),
  ].join('\n');
  return { code: 0, stdout: stdout + '\n', stderr: '' };
}
