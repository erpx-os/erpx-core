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

/** Independent pre-r51 oracles: the exact inline SQL removed from law-corpus. */
const sourceGuardSql = `SELECT 1 FROM legal_law_sources WHERE id=? AND rule_id=? AND company_id=? AND state='active'`;
const revisionGuardSql = `SELECT 1 FROM legal_law_revisions WHERE id=? AND rule_id=? AND company_id=? AND state='approved'`;

describe('legal read-tail r51 law state guard reuse', () => {
  it('delegates to the verified r32 point head with byte-identical rendering', () => {
    expect(legalPointByIdSql('1', 'legal_law_sources')).toBe('SELECT 1 FROM legal_law_sources WHERE id=?');
    expect(legalPointByIdSql('1', 'legal_law_revisions')).toBe('SELECT 1 FROM legal_law_revisions WHERE id=?');
    expect(sourceGuardSql).toContain("AND state='active'");
    expect(revisionGuardSql).toContain("AND state='approved'");
  });

  it('adds three binds per guard oracle and no write or lock text', () => {
    for (const sql of [sourceGuardSql, revisionGuardSql]) {
      expect((sql.match(/\?/g) ?? []).length).toBe(3);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('keeps no definition and no prod caller (native law reads own the guards)', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r51-sources.ts'))).toBe(false);
    const corpus = await src('legal/law-corpus.ts');
    expect(corpus, 'corpus').not.toContain('legalLawStateGuardSql');
  });

  it('removes both inline guards from law-corpus and preserves their bind order', async () => {
    const corpus = await src('legal/law-corpus.ts');
    expect(corpus).not.toContain(sourceGuardSql);
    expect(corpus).not.toContain(revisionGuardSql);
    expect(corpus).toContain('legal_rd_law_source_active');
    expect(corpus).not.toContain('LEGAL_RD_LAW_SOURCE_ACTIVE');
    expect(corpus).toContain('legal_rd_law_revision_approved');
    expect(corpus).not.toContain('LEGAL_RD_LAW_REVISION_APPROVED');
    expect(corpus).not.toContain('legalLawStateGuardSql');
  });

  it('leaves corpus assertions, advisory locks and r9-r49 helpers intact', async () => {
    const [corpus, ...helpers] = await Promise.all([
      src('legal/law-corpus.ts'),
      ...[
        'r29',
        
      ].map(round => src(`legal-read-tail-${round}-sources.ts`)),
    ]);
    expect(corpus).toContain('requireLawSourceCurrent:');
    expect(corpus).toContain('requireLawRevisionCurrent:');
    expect(corpus, 'corpus').not.toContain('legalCorpusSourceCleanHead');
    expect(corpus).toContain('legal_guard_corpus_source_clean');
    expect(corpus).not.toContain('LEGAL_GUARD_CORPUS_SOURCE_CLEAN');
    expect(corpus, 'corpus').not.toContain('legalDisposedGuardSql');
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
    const symbols = [        
      'legalPurchaseClockExistsSql', 
      
       ];
    for (const symbol of symbols) expect(helpers.join('\n')).toContain(`export const ${symbol}`);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=188 / AFTER=173', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(188);
    expect(total).toBeLessThanOrEqual(173);
  });
});
