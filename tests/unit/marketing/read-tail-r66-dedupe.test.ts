import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { marketingPointExistsSql } from '../../../modules/marketing/server/src/adapters/marketing-point-exists-sql';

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

describe('marketing read-tail r66 point-existence head cutover', () => {
  it('emits byte-identical probes for both admitted FROM gaps', () => {
    expect(marketingPointExistsSql('t', 'id=?')).toBe('SELECT 1 FROM t WHERE id=?');
    expect(marketingPointExistsSql('(rows) actual', 'id=?', '')).toBe('SELECT 1 FROM(rows) actual WHERE id=?');
  });

  it('deletes the local selection token and delegates to the shared head', async () => {
    const head = await src('marketing-point-exists-sql.ts');
    expect(head.match(/SELECT /g)).toBeNull();
    expect(head).toContain("import { marketingSelectHeadSql } from './select-head-sql';");
    expect(head).toContain("marketingSelectHeadSql('1', fill(contract.pointExistsTail, {gap, source, where}))");
    expect(await src('attachment-owner-version-guard.ts')).toContain('marketingPointExistsSql(');
    expect(await src('crm-purchase-sources.ts')).not.toContain('marketingPointExistsSql(');
    expect(await src('package-obligations.ts')).not.toContain('marketingPointExistsSql(');
    // The private attachment reader left this family: its actor-scope witness
    // and image snapshot are planned on the owner native ports, so it composes
    // no local selection head.
    const attachment = await src('attachment-read.ts');
    expect(attachment).not.toContain('marketingPointExistsSql(');
    expect(attachment).toContain('(await identityAccessWorkforceActorScope(database,actor)).first()');
    expect(attachment).toContain('nativeMarketingReadFirst<{image:string}>(target===');
    expect(await src('record-purchases.ts')).not.toContain("'marketing-source-exists'");
  });

  it('retirement:ts-statements is BEFORE=4 -> AFTER=3', async () => {
    expect(await selectTokens()).toBe(0);
  });
});
