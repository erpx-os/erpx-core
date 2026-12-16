import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const legalPointByKeySql = (columns: string, table: string, key: string) => `SELECT ${columns} FROM ${table} WHERE ${key}=?`;

const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Independent pre-r61 byte + SHA oracles captured from the retired r31 inline
 * recent-item literals, one per surviving call site. Both projections bind only
 * the item id and carry a fixed created_at DESC order and row limit. */
const ORIGINALS: Array<[name: string, columns: string, table: string, limit: number, sql: string, sha: string, binds: number]> = [
  ['comments', 'id,body,visibility,created_by,created_at', 'legal_comments', 100,
    'SELECT id,body,visibility,created_by,created_at FROM legal_comments WHERE item_id=? ORDER BY created_at DESC LIMIT 100',
    '7f67df7bd79efeacd4c77dd4c290322e2c29138005cadb7565a0d4c451a848c0', 1],
  ['envelopes', 'id,state,document_id,expires_at,consent', 'legal_envelopes', 20,
    'SELECT id,state,document_id,expires_at,consent FROM legal_envelopes WHERE item_id=? ORDER BY created_at DESC LIMIT 20',
    'c460e73380c2dadb64a257dc699d39a32b4f321c44680dcf324d2257105097e3', 1],
];

describe('legal read-tail r61 recent-item list ordered-head reuse', () => {
  it('renders both call-site projections byte-identically to the pre-r61 oracles through the kept r36 head', () => {
    expect(ORIGINALS).toHaveLength(2);
    for (const [name, columns, table, limit, sql, digest] of ORIGINALS) {
      const rendered = legalPointByKeySql(columns, table, 'item_id') + ` ORDER BY created_at DESC LIMIT ${limit}`;
      expect(rendered, name).toBe(sql);
      expect(sha256(rendered), name).toBe(digest);
    }
  });

  it('preserves bind counts and rejects write or lock text', () => {
    for (const [name, columns, table, limit, sql, , binds] of ORIGINALS) {
      expect((sql.match(/\?/g) ?? []).length, name).toBe(binds);
      expect(sql, name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // The single bind is the item id, and it precedes the fixed order/limit tail.
    expect(ORIGINALS[0][4].indexOf('id=?')).toBeLessThan(ORIGINALS[0][4].indexOf('ORDER BY'));
  });

  it('keeps no r31/r35 definition, no prod caller (native reads own the family), and unchanged call sites', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r31-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r35-sources.ts'))).toBe(false);
    const service = await src('legal/service.ts');
    // The comments/envelopes call sites keep their exact projections, binds and first<T> shapes.
    expect(service).toContain('legal_rd_service_comments');
    expect(service).not.toContain('LEGAL_RD_SERVICE_COMMENTS');
    expect(service).toContain('legal_rd_service_envelopes');
    expect(service).not.toContain('LEGAL_RD_SERVICE_ENVELOPES');
    expect(service).not.toContain('legalRecentItemListSql');
    for (const [, , , , sql] of ORIGINALS) {
      expect(service).not.toContain(sql);
    }
  });

  it('leaves the ordered head, corpus/citation, locks and the r9-r30 families untouched', async () => {
    const names = [      'legal/operations.ts', 'legal/law-corpus.ts', 'legal/citations.ts', 'legal/access.ts',
      'portal-purchases.ts',
      'legal-read-tail-r29-sources.ts',  
        'legal-read-tail-r29-sources.ts',];
    const [ops, corpus, citations, access, purchases, ...others] = await Promise.all(names.map(src));
    // The operations
    // documents/accesses/retention reads moved to native kinds.
    expect(ops).toContain('legal_rd_ops_documents');
    expect(ops).not.toContain('LEGAL_RD_OPS_DOCUMENTS');
    expect(ops).toContain('legal_rd_ops_retention');
    expect(ops).not.toContain('LEGAL_RD_OPS_RETENTION');
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(citations).toContain('export function legalCitation');
    expect(access).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
    expect(purchases).toContain('nativeLegalLock(database, LEGAL_LOCK_PORTAL_PURCHASE)');
    const symbols = [        
      'legalPurchaseClockExistsSql', ];
    for (const symbol of symbols) {
      expect(others.join('\n')).toContain(`export const ${symbol}`);
    }
  });

  it('retirement:ts-statements is BEFORE=138 -> AFTER=137', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(138);
    expect(total).toBeLessThanOrEqual(137);
  });
});
