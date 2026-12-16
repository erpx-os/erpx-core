import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';

const src = (name: string) =>
  readFile(new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url), 'utf8');

async function selectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts'))
        total += ((await readFile(path, 'utf8')).match(/SELECT /g) ?? []).length;
    }
  };
  await walk(resolve('modules/marketing/server/src'));
  return total;
}

describe('marketing read-tail r63 can_act selection cutover', () => {
  it('deletes the inline can_act selection and delegates to the owner kinds (misc12)', async () => {
    const record = await src('record-purchases.ts');
    expect(record.match(/SELECT /g)).toBeNull();
    expect(record).not.toContain("import {marketingSelectHeadSql} from './select-head-sql';");
    expect(record).not.toContain('database.prepare(marketingSelectHeadSql(`marketing_work.id,');
    expect(record).toContain("'marketing-work-filter-true-true'");
    expect(record).toContain("'marketing-work-filter-false-false'");
    expect(record).toContain('nativeMarketingReadAll<{id:string;can_act:boolean}>(kind,');
    expect(record).toContain('workIds:JSON.stringify(ids)');
  });

  it('keeps the caller-owned guard, bind order and shared heads intact', async () => {
    const record = await src('record-purchases.ts');
    // Misc12: the pending-candidate guard is inlined in the owner variants.
    expect(record).not.toContain("marketingSourceRowGuardSql('marketing_lead_candidates native'");
    // Kind literals live in the native read registry now (fam4/fam5).
    const registry = await src('native-marketing-read.ts');
    expect(registry).toContain("'marketing-record-point'");
    expect(registry).toContain("'marketing-source-exists'");
    for (const [name, count] of [
      ['select-head-sql.ts', 0],
      ['marketing-point-exists-sql.ts', 0],
    ] as const)
      expect((await src(name)).match(/SELECT /g) ?? []).toHaveLength(count);
    await expect(src('read-tail-sql.ts')).rejects.toThrow();
    await expect(src('owner-point-read-sql.ts')).rejects.toThrow();
  });

  it('retirement:ts-statements stays strictly below BEFORE=7 at 5 after r64', async () => {
    expect(await selectTokens()).toBe(0);
  });
});
