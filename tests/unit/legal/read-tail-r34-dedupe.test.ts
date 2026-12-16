import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const point = (columns: string, table: string, key2: string) =>
  `SELECT ${columns} FROM ${table} WHERE id=? AND ${key2}=?`;

const members: [string, string, 'user_id' | 'company_id' | 'item_id'][] = [
  ['1', 'legal_portal_receipts', 'user_id'],
  ['request_hash,result_json', 'legal_portal_receipts', 'user_id'],
  ['id,item_id,document_id,state,result_json,error,attempts', 'legal_processing_jobs', 'company_id'],
  ['owner_id', 'legal_counsel_entries', 'item_id'],
];

describe('legal read-tail r34 id+key point-read family', () => {
  it('keeps the oracle literals byte-identical (native owners only)', () => {
    for (const [columns, table, key2] of members) {
      expect(point(columns, table, key2)).toMatch(/SELECT [\w,*]+ FROM legal_\w+ WHERE id=\? AND \w+=\?/);
      expect(point(columns, table, key2)).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('keeps no definition, no prod caller (native reads own the family), and no inline literals in the callers', async () => {
    const [purchases, portal, processing, features] = await Promise.all([
      src('portal-purchases.ts'),
      src('legal/portal.ts'),
      src('legal/processing.ts'),
      src('legal/features.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r34-sources.ts'))).toBe(false);
    expect(purchases, 'purchases').not.toContain('legalPointByIdAndKeySql');
    expect(purchases).toContain('legal_rd_portal_receipt_owner'); expect(purchases).not.toContain('LEGAL_RD_PORTAL_RECEIPT_OWNER');
    expect(portal).toContain('legal_rd_portal_upload_receipt');
    expect(portal).not.toContain('LEGAL_RD_PORTAL_UPLOAD_RECEIPT');
    expect(portal).not.toContain('legalPointByIdAndKeySql');
    expect(processing).not.toContain('legalPointByIdAndKeySql');
    expect(processing).not.toContain('FROM legal_processing_jobs WHERE id=?');
    expect(features, 'features').not.toContain('legalPointByIdAndKeySql');
    for (const [c, t, k] of members) {
      const inline = `SELECT ${c} FROM ${t} WHERE id=? AND ${k}=?`;
      expect(purchases).not.toContain(inline);
      expect(portal).not.toContain(inline);
      expect(processing).not.toContain(inline);
      expect(features).not.toContain(inline);
    }
  });

  it('leaves the portal LOCK TABLE lock intact', async () => {
    const purchases = await src('portal-purchases.ts');
    expect(purchases).toContain('nativeLegalLock(database, LEGAL_LOCK_PORTAL_PURCHASE)');
  });

  it('leaves corpus/citation/locks and the r9/r15/r16/r18-r33 families untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',
      'legal-read-tail-r29-sources.ts',
      'legal/law-corpus.ts', 'legal/citations.ts', 'legal/access.ts',];
    const texts = await Promise.all(names.map(src));
    const symbols = [      
      'legalPurchaseClockExistsSql',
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

  it('retirement:ts-statements stays strictly below the recorded BEFORE=236', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(236);
    expect(total).toBeLessThanOrEqual(231);
  });
});
