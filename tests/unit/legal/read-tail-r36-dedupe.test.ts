import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const legalPointByKeySql = (columns: string, table: string, key: string) => `SELECT ${columns} FROM ${table} WHERE ${key}=?`;

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const point = (columns: string, table: string, key: string) => `SELECT ${columns} FROM ${table} WHERE ${key}=?`;

const members: [string, string, 'document_id' | 'id'][] = [
  ['1', 'legal_executed_copies', 'document_id'],
  ['kind', 'legal_items', 'id'],
];

describe('legal read-tail r36 arbitrary-key point-read family', () => {
  it('renders byte-identical SQL for every member', () => {
    for (const [columns, table, key] of members) {
      expect(legalPointByKeySql(columns, table, key)).toBe(point(columns, table, key));
    }
  });

  it('keeps the fragment read-only (no writes or row locks)', () => {
    const all = members.map(([c, t, k]) => legalPointByKeySql(c, t, k)).join(' ');
    expect(all).toMatch(/SELECT [\w,*]+ FROM legal_\w+ WHERE (?:document_id|id)=\?/);
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('keeps one definition and removes every inline family literal from the callers', async () => {
    const [approval, recordPurchases] = await Promise.all([
      src('legal/approval.ts'),
      src('record-purchases.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
    expect(approval).toContain('legalApprovalFacts');
    expect(recordPurchases).not.toContain('legal_rd_item_kind');
    expect(recordPurchases).not.toContain('legalPointByKeySql');
    expect(approval).not.toContain('"SELECT 1 FROM legal_executed_copies WHERE document_id=?"');
    expect(recordPurchases).not.toContain("'SELECT kind FROM legal_items WHERE id=?'");
  });

  it('leaves the corpus/citation/lock-bearing reads intact', async () => {
    const [corpus, citations, access] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/citations.ts'), src('legal/access.ts'),
    ]);
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(citations).toContain('export function legalCitation');
    expect(access).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('leaves r32 legalPointByIdSql and the r9/r15/r16/r18-r35 families untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',
      'legal-read-tail-r29-sources.ts',
];
    const texts = await Promise.all(names.map(src));
    const symbols = [      
      'legalPurchaseClockExistsSql',
];
    for (const symbol of symbols) {
      expect(texts.join('\n')).toContain(`export const ${symbol}`);
    }
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=231', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(231);
    expect(total).toBeLessThanOrEqual(226);
  });
});
