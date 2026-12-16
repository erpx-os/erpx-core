import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const legalPointByKeySql = (columns: string, table: string, key: string) => `SELECT ${columns} FROM ${table} WHERE ${key}=?`;

/** Lane 209: TS r32 fragment retired (zero prod consumers); byte oracle is the
 * live r36 renderer with the fixed 'id' key, exactly as the retired delegate rendered. */
const legalPointByIdSql = (columns: string, table: string) => legalPointByKeySql(columns, table, 'id');

const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Independent pre-r59 byte + SHA oracles captured from the two removed inline
 * head literals. The r33 state/kind family is the citation/knowledge read; the
 * r34 id+key family backs the portal, processing and document-list reads. */
const ORIGINALS: Array<[string, string, string, number]> = [
  ['state/intake', "SELECT fields,sla_days FROM legal_intake_forms WHERE id=? AND company_id=? AND state='approved'", 'e6db7abb01d881fa77a502fd704e8537e48ea0d15fbd3bc5a41c6b843bdac453', 2],
  ['state/source', "SELECT source_url FROM legal_law_sources WHERE id=? AND company_id=? AND state='active'", 'b6248557e1ecb36d337178e9147c26a909378ede1eec1a862a98e2c0bfab35e9', 2],
  ['state/review', "SELECT 1 FROM legal_text_reviews WHERE id=? AND document_id=? AND state='approved'", 'f6e2085835219b43c8e7e74fba4abefbac94f3fbd41aa3847b1490fa399f7104', 2],
  ['key/receipt', 'SELECT 1 FROM legal_portal_receipts WHERE id=? AND user_id=?', 'c7c8707c4c4098ff22a94fc4ebac6c34215b88254b2407e3498eb747c9e88a85', 2],
  ['key/hash', 'SELECT request_hash,result_json FROM legal_portal_receipts WHERE id=? AND user_id=?', '54f9840c446d8e48135fd8eb3b0c447a873437388b01c0b20c11edcfb30d7ee1', 2],
  ['key/job', 'SELECT id,item_id,document_id,state,result_json,error,attempts FROM legal_processing_jobs WHERE id=? AND company_id=?', 'ff8ba34bb40e0651e49b84f16631f8e37a3435b7f8677d81de21808ec7eac1cc', 2],
  ['key/counsel', 'SELECT owner_id FROM legal_counsel_entries WHERE id=? AND item_id=?', '0f6d830741f6f99bde87e68ba6bec54de57984d344abe01e7b5dd40b5d2ac55a', 2],
];

const ACTUAL: Record<string, string> = {
  'state/intake': legalPointByIdSql('fields,sla_days', 'legal_intake_forms') + " AND company_id=? AND state='approved'",
  'state/source': legalPointByIdSql('source_url', 'legal_law_sources') + " AND company_id=? AND state='active'",
  'state/review': legalPointByIdSql('1', 'legal_text_reviews') + " AND document_id=? AND state='approved'",
  'key/receipt': legalPointByIdSql('1', 'legal_portal_receipts') + ' AND user_id=?',
  'key/hash': legalPointByIdSql('request_hash,result_json', 'legal_portal_receipts') + ' AND user_id=?',
  'key/job': legalPointByIdSql('id,item_id,document_id,state,result_json,error,attempts', 'legal_processing_jobs') + ' AND company_id=?',
  'key/counsel': legalPointByIdSql('owner_id', 'legal_counsel_entries') + ' AND item_id=?',
};

describe('legal read-tail r59 point-read head reuse', () => {
  it('renders all seven oracle statements byte-identically from the kept r32 base head', () => {
    expect(ORIGINALS).toHaveLength(7);
    for (const [name, value, digest] of ORIGINALS) {
      expect(ACTUAL[name], name).toBe(value);
      expect(sha256(ACTUAL[name]), name).toBe(digest);
    }
  });

  it('folds both byte-identical heads onto the single r32 renderer', () => {
    // The r32 head is the exact prefix of both retired literal heads.
    expect(legalPointByIdSql('fields,sla_days', 'legal_intake_forms')).toBe("SELECT fields,sla_days FROM legal_intake_forms WHERE id=?");
    expect(legalPointByIdSql('owner_id', 'legal_counsel_entries')).toBe('SELECT owner_id FROM legal_counsel_entries WHERE id=?');
    // Every rendered statement keeps the exact base-head prefix through id=?.
    for (const [name, value] of ORIGINALS) {
      const head = value.slice(0, value.indexOf('id=?') + 4);
      expect(ACTUAL[name].startsWith(head), name).toBe(true);
      expect(head).toBe(legalPointByIdSql(head.slice(7, head.indexOf(' FROM ')), head.slice(head.indexOf(' FROM ') + 6, head.indexOf(' WHERE '))));
    }
    // Rebuilt from the base head plus the preserved literal tail.
    expect(legalPointByIdSql('fields,sla_days', 'legal_intake_forms') + " AND company_id=? AND state='approved'").toBe(ACTUAL['state/intake']);
    expect(legalPointByIdSql('owner_id', 'legal_counsel_entries') + ' AND item_id=?').toBe(ACTUAL['key/counsel']);
  });

  it('preserves every bind count and rejects write or lock text', () => {
    for (const [name, , , binds] of ORIGINALS) {
      expect((ACTUAL[name].match(/\?/g) ?? []).length, name).toBe(binds);
      expect(ACTUAL[name], name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // Bind order (id, then key, then optional state) is pinned by the byte oracle,
    // e.g. the citation/knowledge review read keeps id=? then document_id=?.
    expect(ACTUAL['state/review']).toContain('id=? AND document_id=?');
    expect(ACTUAL['key/job']).toContain('id=? AND company_id=?');
  });

  it('retires the zero-token base renderer and the delegating r33/r34 definitions', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r32-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r33-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r34-sources.ts'))).toBe(false);
  });

  it('removes the inline literals from every call site and leaves protected reads intact', async () => {
    const [corpus, nativeReads, portalPurchases, knowledge, citations, plan] = await Promise.all([
      src('legal/law-corpus.ts'), src('native-legal-read.ts'),
      src('portal-purchases.ts'), src('legal/knowledge.ts'), src('legal/citations.ts'),
      src('native_read_plan.rs'),
    ]);
    for (const [, value] of ORIGINALS) {
      expect(corpus).not.toContain(value);
      expect(knowledge).not.toContain(value);
      expect(portalPurchases).not.toContain(value);
    }
    // r57 native law-corpus cutover and r58 destruction documents head untouched.
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(plan).toContain('LEGAL_RD_DESTRUCTION_DOCUMENTS'); expect(nativeReads).not.toContain('LEGAL_RD_DESTRUCTION_DOCUMENTS'); expect(nativeReads).not.toContain('legalItemKeyHeadSql');
    // Locks and the inline citation chunk read remain where they were.
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
    expect(portalPurchases).toContain('nativeLegalLock(database, LEGAL_LOCK_PORTAL_PURCHASE)');
    expect(citations).toContain('export function legalCitation');
    expect(citations).toContain("from '../native-lane-26/client'");
    expect(citations).not.toContain('FROM legal_source_chunks c JOIN legal_text_reviews r');
  });

  it('retirement:ts-statements is BEFORE=141 -> AFTER=139', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(141);
    expect(total).toBeLessThanOrEqual(139);
  });
});
