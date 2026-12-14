import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const file = new URL('../../../modules/talent/server/src/adapters/package-obligations.ts', import.meta.url);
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

describe('talent read-tail r23 scoped-materialized CTE family dedupe', () => {
  it('moves the company-scoped materialized facts plan into the native registry', async () => {
    const [text, native] = await Promise.all([readFile(file, 'utf8'), readFile(registry, 'utf8')]);
    expect(native).toContain('pub const RD_PACKAGE_OBLIGATION_FACTS: &str = "talent_rd_package_obligation_facts"');
    expect(native).toContain('WITH scope AS(SELECT ?::text company_id),requisitions AS MATERIALIZED');
    expect(native).toContain("'requisition' kind,r.id,r.version,r.status state");
    expect(text).toContain('executeNativeAll<{kind:string;id:string;version:number;state:string;pending:boolean}>(database,await nativeTalentPlan("talent_rd_package_obligation_facts",[input.companyId]))');
    expect(text).not.toContain('scopedMaterialized');
    expect(text).not.toContain('database.prepare');
    expect(text).not.toContain('LOCK TABLE');
  });

  it('keeps source locks and consumers; the dead settlement sources are deleted', async () => {
    const text = await readFile(file, 'utf8');
    for (const ref of [
      'executeNativeAll(database,await nativeTalentPlan("talent_rd_package_obligation_locks",[]))',
      'talentSettlementPlacementReadLocks(database)',
      'export async function lockTalentPackageObligationSources',
      'export async function talentPackageObligations',
    ]) expect(text, ref).toContain(ref);
    expect(text).not.toContain('talentPackageSettlementSources');
    expect(text).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
  });

  it('lowers the talent owner SELECT KPI strictly below BEFORE=48 to 0', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(40);
  });
});
