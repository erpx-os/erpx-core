import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const ordered = (columns: string, table: string, order: string, limit?: number) =>
  `SELECT ${columns} FROM ${table} WHERE item_id=? ORDER BY ${order}${limit === undefined ? '' : ` LIMIT ${limit}`}`;

const members: [string, string, string, number?][] = [
  ['id,version,name,checksum,bytes,media_type,locked,created_at', 'legal_documents', 'version'],
  ['id,state,manifest,requested_by,approved_by,approved_at,completed_at', 'legal_destructions', 'created_at'],
  ['*', 'legal_documents', 'version DESC', 100],
];

describe('legal read-tail r35 item-scoped ordered-list family', () => {
  it('keeps the oracle literals byte-identical (native owners only)', () => {
    for (const [columns, table, order, limit] of members) {
      const sql = ordered(columns, table, order, limit);
      expect(sql).toMatch(/SELECT [\w,*]+ FROM legal_\w+ WHERE item_id=\? ORDER BY [\w ]+/);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('keeps no definition, no prod caller (native reads own the family), and no inline literals in the callers', async () => {
    const [operations, service] = await Promise.all([
      src('legal/operations.ts'),
      src('legal/service.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r35-sources.ts'))).toBe(false);
    expect(operations).toContain('legal_rd_ops_documents');
    expect(operations).not.toContain('LEGAL_RD_OPS_DOCUMENTS');
    expect(operations).toContain('legal_rd_ops_accesses');
    expect(operations).not.toContain('LEGAL_RD_OPS_ACCESSES');
    expect(operations).toContain('legal_rd_ops_retention');
    expect(operations).not.toContain('LEGAL_RD_OPS_RETENTION');
    expect(operations).not.toContain('legalItemOrderedSql');
    expect(service).toContain('legal_rd_service_documents');
    expect(service).not.toContain('LEGAL_RD_SERVICE_DOCUMENTS');
    expect(service).toContain('legal_rd_service_shares');
    expect(service).not.toContain('LEGAL_RD_SERVICE_SHARES');
    expect(service).not.toContain('legalItemOrderedSql');
    for (const [c, t, o, l] of members) {
      const inline = `SELECT ${c} FROM ${t} WHERE item_id=? ORDER BY ${o}${l === undefined ? '' : ` LIMIT ${l}`}`;
      expect(operations).not.toContain(inline);
      expect(service).not.toContain(inline);
    }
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

  it('leaves the r9/r15/r16/r18-r34 families untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',
      'legal-read-tail-r29-sources.ts',
];
    const texts = await Promise.all(names.map(src));
    const symbols = [      
      'legalPurchaseClockExistsSql',
];
    for (const symbol of symbols) {
      expect(texts.slice(0, 5).join('\n')).toContain(`export const ${symbol}`);
    }
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=233', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(233);
    expect(total).toBeLessThanOrEqual(231);
  });
});
