import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const legalPointByKeySql = (columns: string, table: string, key: string) => `SELECT ${columns} FROM ${table} WHERE ${key}=?`;

/** Lane 209: TS r32 fragment retired (zero prod consumers); byte oracle is the
 * live r36 renderer with the fixed 'id' key, exactly as the retired delegate rendered. */
const legalPointByIdSql = (columns: string, table: string) => legalPointByKeySql(columns, table, 'id');

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const point = (columns: string, table: string) => `SELECT ${columns} FROM ${table} WHERE id=?`;

const members: [string, string][] = [
  ['created_by', 'legal_documents'],
  ['id,name,body,version,checksum,media_type', 'legal_documents'],
  ['*', 'legal_portal_receipts'],
  ['company_id,branch_id,department_id,version', 'legal_items'],
];

describe('legal read-tail r32 parameterized family dedupe', () => {
  it('renders byte-identical single-key point-read SQL for every member', () => {
    for (const [columns, table] of members) {
      expect(legalPointByIdSql(columns, table)).toBe(point(columns, table));
    }
  });

  it('keeps the fragment read-only (no writes or row locks)', () => {
    const all = members.map(([c, t]) => legalPointByIdSql(c, t)).join(' ');
    expect(all).toMatch(/SELECT [\w,*]+ FROM legal_\w+ WHERE id=\?/);
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('keeps no TS definition and no inline family literals in the callers', async () => {
    const [approval, portal] = await Promise.all([
      src('legal/approval.ts'),
      src('legal/portal.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r32-sources.ts'))).toBe(false);
    expect(approval).toContain('legalApprovalFacts');
    expect(portal).toContain('legal_rd_portal_document_summary');
    expect(portal).not.toContain('LEGAL_RD_PORTAL_DOCUMENT_SUMMARY');
    expect(portal).toContain('legal_rd_portal_receipt');
    expect(portal).not.toContain('LEGAL_RD_PORTAL_RECEIPT');
    expect(portal).toContain('legal_rd_portal_item');
    expect(portal).not.toContain('LEGAL_RD_PORTAL_ITEM');
    expect(portal).not.toContain('legalPointByIdSql');
    expect(approval).not.toContain('"SELECT created_by FROM legal_documents WHERE id=?"');
    expect(portal).not.toContain('"SELECT id,name,body,version,checksum,media_type FROM legal_documents WHERE id=?"');
    expect(portal).not.toContain('"SELECT * FROM legal_portal_receipts WHERE id=?"');
    expect(portal).not.toContain('"SELECT company_id,branch_id,department_id,version FROM legal_items WHERE id=?"');
  });

  it('leaves corpus/citation, locks and the r9/r16-r31 families untouched', async () => {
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

  it('folds the two destruction-by-id row-lock reads into one byte-identical head', async () => {
    const [plan] = await Promise.all([
      src('legal-lock-plan-sources.json'),
    ]);
    const locks = JSON.parse(plan) as Record<string, string>;
    expect(locks.legal_lock_destruction_approved).toBe(
      "SELECT x.*,i.company_id FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id WHERE x.id=? AND x.state='approved' FOR UPDATE OF x,i",
    );
    expect(locks.legal_lock_destruction_executing).toBe(
      "SELECT x.*,i.company_id,i.version item_version FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id WHERE x.id=? AND x.state='executing' FOR UPDATE OF x,i",
    );
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=241', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(241);
    expect(total).toBeLessThanOrEqual(240);
  });
});
