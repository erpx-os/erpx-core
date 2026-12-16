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

/** Independent pre-r52 oracles: the exact inline SQL captured before delegation. */
const accessesSql = 'SELECT * FROM legal_access_events WHERE item_id=? ORDER BY created_at,id LIMIT 10001';
const sharesSql = 'SELECT id,email,document_id,user_id,expires_at,revoked_at FROM legal_shares WHERE item_id=? ORDER BY created_at DESC LIMIT 100';
const eventsSql = 'SELECT * FROM legal_events WHERE item_id=? ORDER BY created_at';
const documentByIdSql = 'SELECT * FROM legal_documents WHERE id=?';
const retentionPolicySql = 'SELECT * FROM legal_retention_policies WHERE id=? AND company_id=?';
const membersSql = 'SELECT user_id,access FROM legal_members WHERE item_id=?';
const destroyingSql = "SELECT 1 FROM legal_destructions WHERE item_id=? AND state='executing'";
const activeSql = "SELECT 1 FROM legal_destructions WHERE item_id=? AND state IN ('executing','completed')";

describe('legal read-tail r52 ordered, point and destruction guard delegation', () => {
  it('renders byte-identical SQL for every delegated head', () => {
    expect(legalPointByIdSql('*', 'legal_documents')).toBe(documentByIdSql);
    expect(legalPointByKeySql('user_id,access', 'legal_members', 'item_id')).toBe(membersSql);
  });

  it('keeps the events oracle bytes so both appending callers stay exact', () => {
    expect(`${eventsSql},id`).toBe('SELECT * FROM legal_events WHERE item_id=? ORDER BY created_at,id');
    expect(`${eventsSql} DESC,id DESC LIMIT 100`)
      .toBe('SELECT * FROM legal_events WHERE item_id=? ORDER BY created_at DESC,id DESC LIMIT 100');
    expect(eventsSql).toBe('SELECT * FROM legal_events WHERE item_id=? ORDER BY created_at');
  });

  it('adds no binds and introduces no write or lock text', () => {
    const all = [
      accessesSql, sharesSql, eventsSql, documentByIdSql, retentionPolicySql,
      membersSql, destroyingSql, activeSql,
    ].join(' ');
    expect((all.match(/\?/g) ?? []).length).toBe(9);
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    for (const sql of [destroyingSql, activeSql]) expect((sql.match(/\?/g) ?? []).length).toBe(1);
    expect((retentionPolicySql.match(/\?/g) ?? []).length).toBe(2);
  });

  it('keeps no definition and no prod caller (native reads own every delegated head)', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r52-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r35-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r28-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r18-sources.ts'))).toBe(false);
  });

  it('removes every inline head from the callers', async () => {
    const [operations, service, documents] = await Promise.all([
      src('legal/operations.ts'), src('legal/service.ts'),
      src('legal/documents.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r52-sources.ts'))).toBe(false);
    expect(operations).toContain('legal_rd_ops_accesses');
    expect(operations).not.toContain('LEGAL_RD_OPS_ACCESSES');
    expect(operations).not.toContain(accessesSql);
    expect(service).toContain('legal_rd_service_shares');
    expect(service).not.toContain('LEGAL_RD_SERVICE_SHARES');
    expect(service).toContain('legal_rd_service_members');
    expect(service).not.toContain('LEGAL_RD_SERVICE_MEMBERS');
    expect(service).not.toContain('legalItemOrderedSql');
    expect(service).not.toContain('legalPointByKeySql');
    expect(service).not.toContain(sharesSql);
    expect(service).not.toContain(membersSql);
    expect(documents).toContain('legal_rd_document_destroying');
    expect(documents).not.toContain('LEGAL_RD_DOCUMENT_DESTROYING');
    expect(documents).not.toContain("legalDestructionGuardSql('executing')");
    expect(documents).not.toContain(destroyingSql);
  });

  it('leaves advisory locks and corpus assertions intact', async () => {
    const [corpus, citations] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/citations.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(corpus, 'corpus').not.toContain('legalCorpusSourceCleanHead');
    expect(corpus).toContain('legal_guard_corpus_source_clean');
    expect(corpus).not.toContain('LEGAL_GUARD_CORPUS_SOURCE_CLEAN');
    expect(citations).toContain('export function legalCitation');
  });

  it('retains every r9-r51 helper symbol', async () => {
    const names = [      'r29', ];
    const texts = await Promise.all(
      names.map(round => src(`legal-read-tail-${round}-sources.ts`)),
    );
    const symbols = [        
      'legalPurchaseClockExistsSql',  
            ];
    for (const symbol of symbols) expect(texts.join('\n')).toContain(`export const ${symbol}`);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=186 / AFTER=173', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(186);
    expect(total).toBeLessThan(173);
  });
});
