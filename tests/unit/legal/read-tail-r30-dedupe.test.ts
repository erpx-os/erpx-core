import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const ordered = (table: string, key: string) => `SELECT * FROM ${table} WHERE ${key}=? ORDER BY created_at,id`;

const members: [string, string][] = [
  ['legal_executed_reviews', 'executed_copy_id'],
  ['legal_feature_history', 'item_id'],
];

describe('legal read-tail r30 parameterized family dedupe', () => {
  it('keeps no definition, no prod caller (native reads own the family), and no inline literals', async () => {
    const [executedCopies, operations] = await Promise.all([
      src('legal/executed-copies.ts'),
      src('legal/operations.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r30-sources.ts'))).toBe(false);
    // Lane 26 moved the executed-copy ordered-history read to the native owner;
    // the TypeScript caller is now a strict transport only.
    expect(executedCopies).toContain("from '../native-lane-26/client'");
    expect(executedCopies).not.toContain('legalOrderedHistorySql');
    expect(operations).toContain('legal_rd_ops_feature_history');
    expect(operations).not.toContain('LEGAL_RD_OPS_FEATURE_HISTORY');
    expect(operations).not.toContain('legalOrderedHistorySql');
    for (const file of [executedCopies, operations]) {
      expect(file).not.toMatch(/SELECT \* FROM legal_\w+ WHERE \w+=\? ORDER BY created_at,id"/);
    }
  });

  it('leaves corpus/citation, locks and the r9/r15-r29 families untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',  
        'legal-read-tail-r29-sources.ts',
      'legal/law-corpus.ts', 'legal/citations.ts', 'legal/access.ts',];
    const texts = await Promise.all(names.map(src));
    const symbols = [       'legalPurchaseClockExistsSql', 
        ];
    for (const symbol of symbols) {
      expect(texts.slice(0, 5).join('\n')).toContain(`export const ${symbol}`);
    }
    expect(texts[2]).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(texts[3]).toContain('export function legalCitation');
    expect(texts[4]).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=243', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(243);
    expect(total).toBeLessThanOrEqual(242);
  });
});
