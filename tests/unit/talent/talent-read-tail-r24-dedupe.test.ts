import { existsSync } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const file = new URL('../../../modules/talent/server/src/adapters/package-obligations.ts', import.meta.url);
const prefixFile = new URL('../../../modules/talent/server/src/adapters/talent-read-tail-r27-sources.ts', import.meta.url);
const registry = new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url);
const srcDir = new URL('../../../modules/talent/server/src/', import.meta.url);

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('talent read-tail r24 EXISTS-row family dedupe', () => {
  it('moves the five lineage witnesses into the native package facts plan', async () => {
    const native = await readFile(registry, 'utf8');
    for (const fragment of [
      "branch.id=r.branch_id AND branch.company_id=r.company_id AND branch.kind IN ('branch','headquarters')",
      "department.id=r.department_id AND department.company_id=r.company_id AND department.branch_id=r.branch_id AND department.kind='department'",
      "o.application_id=a.id AND o.source_valid AND o.status IN ('declined','withdrawn') AND o.terminal_evidence",
      "o.application_id=a.id AND o.source_valid AND o.status='accepted' AND o.terminal_evidence",
      'h.offer_id=o.id AND h.company_id=o.company_id',
    ]) expect(native, fragment).toContain(fragment);
    expect(native).toContain('pub const RD_PACKAGE_OBLIGATION_FACTS: &str = "talent_rd_package_obligation_facts"');
  });

  it('deletes the exported settlement EXISTS-row family; the native facts plan carries the copy', async () => {
    const text = await readFile(file, 'utf8');
    // The exported settlement sources had no caller; the native facts plan
    // carries its own byte-identical copy (pinned in the first test).
    expect(existsSync(prefixFile)).toBe(false);
    expect(text.split('const existsRow=').length - 1).toBe(0);
    expect(text.split('${existsRow(').length - 1).toBe(0);
    expect(text.split('existsGuardPrefix').length - 1).toBe(0);
    expect(text.split('existsVersionRow').length - 1).toBe(0);
  });

  it('keeps source locks and consumers unchanged', async () => {
    const text = await readFile(file, 'utf8');
    for (const ref of [
      'talent_rd_package_obligation_locks',
      'talentSettlementPlacementReadLocks(database)',
      'export async function lockTalentPackageObligationSources',
      'export async function talentPackageObligations',
    ]) expect(text, ref).toContain(ref);
    expect(text).not.toContain('talentPackageSettlementSources');
    expect(text).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
  });

  it('lowers the talent owner SELECT KPI strictly below BEFORE=47 to 0', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(40);
  });
});
