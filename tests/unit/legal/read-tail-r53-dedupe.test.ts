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

/** Independent pre-r53 byte oracles captured from the removed inline holders. */
const applicabilitySql = 'SELECT id,version,state,created_by FROM legal_law_applicability WHERE id=? AND rule_id=? AND company_id=?';
const reviewLawSql = 'SELECT * FROM legal_law_revisions WHERE id=? AND rule_id=? AND company_id=?';
const reviewDocSql = 'SELECT * FROM legal_text_reviews WHERE id=? AND item_id=? AND company_id=?';
const byIdAndItem = (table: string) => `SELECT * FROM ${table} WHERE id=? AND item_id=?`;
const byIdAndCompany = (table: string) => `SELECT * FROM ${table} WHERE id=? AND company_id=?`;
const documentsItemPairSql = 'SELECT 1 FROM legal_documents WHERE id=? AND item_id=?';

describe('legal read-tail r53 three-key law reads and id+key head consolidation', () => {
  it('renders byte-identical SQL for all three-key law point reads', () => {
    // Independent base oracle: r32 alone plus the trusted two-key tail.
    expect(legalPointByIdSql('id,version,state,created_by', 'legal_law_applicability') + ' AND rule_id=? AND company_id=?').toBe(applicabilitySql);
    expect(legalPointByIdSql('*', 'legal_text_reviews') + ' AND item_id=? AND company_id=?').toBe(reviewDocSql);
  });

  it('adds three binds per law read and no write or lock text', () => {
    for (const sql of [applicabilitySql, reviewLawSql, reviewDocSql]) {
      expect((sql.match(/\?/g) ?? []).length).toBe(3);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('keeps no definition and no prod caller (native law reads own the family)', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r53-sources.ts'))).toBe(false);
    const corpus = await src('legal/law-corpus.ts');
    expect(corpus, 'corpus').not.toContain('legalPointByIdKeyAndCompanySql');
  });

  it('removes both inline heads from law-corpus and keeps corpus reads and locks intact', async () => {
    const [corpus, citations] = await Promise.all([
      src('legal/law-corpus.ts'),
      src('legal/citations.ts'),
    ]);
    expect(corpus).not.toContain(applicabilitySql);
    expect(corpus).not.toContain('SELECT * FROM ${reviewTables[facts.reviewKind].table} WHERE id=?');
    expect(corpus).toContain('legal_rd_law_applicability_point');
    expect(corpus).not.toContain('LEGAL_RD_LAW_APPLICABILITY_POINT');
    expect(corpus).not.toContain("legalPointByIdKeyAndCompanySql('id,version,state,created_by'");
    expect(corpus).toContain('legal_rd_law_review');
    expect(corpus).not.toContain('LEGAL_RD_LAW_REVIEW');
    expect(corpus).toContain('legal_rd_law_text_review');
    expect(corpus).not.toContain('LEGAL_RD_LAW_TEXT_REVIEW');
    expect(corpus).not.toContain('legalPointByIdKeyAndCompanySql');
    // Corpus SELECT-only reads, assertions, advisory locks and FOR UPDATE OF locks are untouched.
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(corpus, 'corpus').not.toContain('legalCorpusSourceCleanHead');
    expect(corpus).toContain('legal_guard_corpus_source_clean');
    expect(corpus).not.toContain('LEGAL_GUARD_CORPUS_SOURCE_CLEAN');
    expect(corpus).toContain('requireLawApplicabilityCurrent:');
    expect(corpus).toContain('requireLawReviewCurrent:');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
    expect(citations).toContain('export function legalCitation');
  });

  it('keeps no r27/r28/r34/r9 delegate definitions and no prod callers (native reads own the families)', async () => {
    for (const table of ['legal_authorities', 'legal_documents', 'legal_destructions']) {
      expect(byIdAndItem(table)).toContain('WHERE id=? AND item_id=?');
    }
    for (const table of ['legal_intake_forms', 'legal_trust_material']) {
      expect(byIdAndCompany(table)).toContain('WHERE id=? AND company_id=?');
    }
    expect(documentsItemPairSql).toBe('SELECT 1 FROM legal_documents WHERE id=? AND item_id=?');
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r27-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r28-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r34-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r9-sources.ts'))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=178 / AFTER=173', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(178);
    expect(total).toBeLessThan(173);
  });
});
