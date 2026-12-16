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

describe('Talent read-tail r38 package-obligations projection-universal family', () => {
  it('retires the five owner sources to the native registry', async () => {
    const text = await readFile(file, 'utf8');
    for (const ref of [
      'const requisitions=`${selectProjection(',
      'const applications=`${selectProjection(',
      "const offerEventPrefix=`EXISTS(${selectProjection('1')} FROM talent_offer_events",
      'const offers=`${selectProjection(',
      'handoffs:`${selectProjection(',
      "receipts:`${selectProjection('*')} FROM talent_hire_consumption_receipts",
      'export const talentPackageSettlementSources',
    ]) expect(text, ref).not.toContain(ref);
    expect(text).not.toContain('selectProjection');
    expect(text).toContain('"talent_rd_package_obligation_facts",[input.companyId]))');
  });

  it('moves the union facts plan into the native registry', async () => {
    const native = await readFile(registry, 'utf8');
    expect(native).toContain('pub const RD_PACKAGE_OBLIGATION_FACTS: &str = "talent_rd_package_obligation_facts"');
    expect(native).toContain('WITH scope AS(SELECT ?::text company_id)');
    for (const anchor of [
      "'requisition' kind",
      "'candidate',c.id",
      "'application',a.id",
      "'proposal',p.id",
      "'offer',o.id",
      'FROM talent_proposals p JOIN applications a',
    ]) expect(native, anchor).toContain(anchor);
    const text = await readFile(file, 'utf8');
    expect(text).toContain('"talent_rd_package_obligation_facts",[input.companyId]))');
    expect(text.match(/SELECT/g) ?? []).toHaveLength(0);
  });

  it('keeps locks, owner boundary and native read ports', async () => {
    const [text, native] = await Promise.all([readFile(file, 'utf8'), readFile(registry, 'utf8')]);
    expect(text).toContain('"talent_rd_package_obligation_locks"');
    expect(text).not.toContain('LOCK TABLE');
    expect(native).toContain('"talent_rd_owner_source_locks"');
    expect(native).toContain('"talent_rd_attachment_source_locks"');
  });

  it('lowers the talent owner SELECT KPI from BEFORE=39 to 0', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(39);
  });
});
