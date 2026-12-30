import { readFileSync } from 'node:fs';

export const manifestTemplate = readFileSync(new URL('Cargo.toml.template', import.meta.url), 'utf8');
export const unitId = /^[a-z][a-z0-9-]*$/;

export function expectedManifest(id: string, depends: readonly string[], standalone = false): string {
  let result = manifestTemplate.replace('<unit>', id);
  if (depends.length > 0) {
    const entries = [...depends].sort().map(dep => `ironhorse-${dep} = { path = "../${dep}" }`);
    result += `\n[dependencies]\n${entries.join('\n')}\n`;
  }
  if (standalone) result += '\n[workspace]\n';
  return result;
}

export function manifestMatches(observed: string, id: string, depends: readonly string[]): boolean {
  return observed === expectedManifest(id, depends) || observed === expectedManifest(id, depends, true);
}
