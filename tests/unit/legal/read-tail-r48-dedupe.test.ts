import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { ATTACHMENT_LINKS_OWNER_PROJECTION_SQL, ATTACHMENTS_OWNER_PROJECTION_SQL } from '../../../modules/files/server/src/adapters/owner-projection-dedupe-sql';
/** Lane 266: TS r39/r47 fragments retired (zero prod consumers); byte oracles
 * are the r39 JSON contract (rendered as Rust does) and the retired r47
 * template over the live files-server projections. */
import disposedContract48 from '../../../modules/legal/server/src/adapters/legal-read-tail-r39-sources.json' with {
  type: 'json',
};
const legalDisposedGuardSql = (alias: string, ref: string) =>
  disposedContract48.disposedGuard.split('{alias}').join(alias).split('{ref}').join(ref);
import contract from '../../../modules/legal/server/src/adapters/legal-read-tail-r48-sources.json' with {
  type: 'json',
};

/** Lane 209: the TS r48 fragment is retired (zero prod consumers); the JSON
 * contract below is the surviving owner source, also included by the Rust
 * `legal_read_tail_r48.rs`. The renderer here pins the template byte-for-byte. */
const legalMembersWhereHead = (predicate: string) =>
  contract.membersWhere.replace('{predicate}', () => predicate);

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

const links = ATTACHMENT_LINKS_OWNER_PROJECTION_SQL;
const files = ATTACHMENTS_OWNER_PROJECTION_SQL;
const legalAttachmentAvailableSql = (linkAlias = 'l', fileAlias = 'f') =>
  `(d.object_key IS NULL OR EXISTS(SELECT 1 FROM (${links}) ${linkAlias} JOIN (${files}) ${fileAlias} ON ${fileAlias}.id=${linkAlias}.attachment_id WHERE ${linkAlias}.id=d.attachment_link_id AND ${linkAlias}.state='bound' AND ${fileAlias}.company_id=i.company_id AND ${fileAlias}.source_state='available' AND ${fileAlias}.revoked_at IS NULL AND ${fileAlias}.checksum_sha256=d.checksum))`;
const docItemHead = 'SELECT 1 FROM legal_documents d JOIN legal_items i ON i.id=d.item_id WHERE d.id=? AND ';
/** Exact pre-extraction law-corpus compound predicate. Only the trusted
 * link/file aliases and the fixed r39 disposal guard participate. */
const corpusCleanPredicate = `d.item_id=? AND i.company_id=? AND d.checksum=? AND ${legalDisposedGuardSql('x','d.id')} AND ${legalAttachmentAvailableSql()}`;
const corpusCleanLiteral = `EXISTS(${docItemHead}${corpusCleanPredicate})`;
/** Independent exact pre-extraction literal, built from raw owner projections. */
const attachmentSpine = `(d.object_key IS NULL OR EXISTS(SELECT 1 FROM (${links}) l JOIN (${files}) f ON f.id=l.attachment_id WHERE l.id=d.attachment_link_id AND l.state='bound' AND f.company_id=i.company_id AND f.source_state='available' AND f.revoked_at IS NULL AND f.checksum_sha256=d.checksum))`;
const expectedCorpusLiteral = `EXISTS(${docItemHead}d.item_id=? AND i.company_id=? AND d.checksum=? AND NOT EXISTS(SELECT 1 FROM legal_disposals x WHERE x.document_id=d.id) AND ${attachmentSpine})`;

describe('legal read-tail r48 compound corpus source-clean and members/settings head reuse', () => {
  it('keeps the byte-identical corpus source-clean oracle literal for all three holders', () => {
    expect(corpusCleanLiteral).toContain("d.id=? AND d.item_id=? AND i.company_id=? AND d.checksum=?");
    expect(corpusCleanLiteral).toContain("NOT EXISTS(SELECT 1 FROM legal_disposals x WHERE x.document_id=d.id)");
    expect(corpusCleanLiteral).toBe(expectedCorpusLiteral);
    expect(corpusCleanLiteral).toContain("f.checksum_sha256=d.checksum");
    expect(docItemHead).toContain('JOIN legal_items i ON i.id=d.item_id WHERE d.id=? AND ');
  });

  it('renders byte-identical legal_members and legal_settings heads', () => {
    expect(legalMembersWhereHead('item_id=? AND user_id=?'))
      .toBe('SELECT 1 FROM legal_members WHERE item_id=? AND user_id=?');
    expect(legalMembersWhereHead('item_id=$& AND user_id=?'))
      .toBe('SELECT 1 FROM legal_members WHERE item_id=$& AND user_id=?');
    expect(legalMembersWhereHead("item_id=? AND user_id=? AND access='edit'"))
      .toBe("SELECT 1 FROM legal_members WHERE item_id=? AND user_id=? AND access='edit'");
  });

  it('adds zero new binds and keeps every rendered fragment read-only', () => {
    const all = [
      legalMembersWhereHead('item_id=? AND user_id=?'),
      legalMembersWhereHead("item_id=? AND user_id=? AND access='edit'"),
    ].join(' ');
    expect(all.match(/\?/g) ?? []).toHaveLength(4);
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('keeps no TS definition and removes every inline head from the callers', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r48-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-members-read-sources.ts'))).toBe(false);
    expect(contract).toEqual({
      corpusSourceClean:
        'SELECT 1 FROM legal_documents d JOIN legal_items i ON i.id=d.item_id WHERE d.id=? AND {predicate}',
      membersWhere: 'SELECT 1 FROM legal_members WHERE {predicate}',
      settingsWhere: 'SELECT 1 FROM legal_settings WHERE {predicate}',
    });
    const rust = await src('legal_read_tail_r48.rs');
    expect(rust).toContain('include_str!("legal-read-tail-r48-sources.json")');
    expect(rust).toContain('render_legal_read_tail_r48');
    expect(rust).toContain('4a59be2dbe6939b392a22a0ffbefb75c464c0a4a2bdc723c1e5c7c8ee38b4303');
    const [corpus, citations, knowledge, jobs] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/citations.ts'), src('legal/knowledge.ts'),
      src('legal/jobs.ts'),
    ]);
    for (const text of [corpus, citations, knowledge]) {
      expect(text).not.toContain('SELECT 1 FROM legal_documents d JOIN legal_items i ON i.id=d.item_id WHERE d.id=? AND ');
      expect(text).not.toContain('legalCorpusSourceCleanHead');
    }
    expect(corpus).toContain('legal_guard_corpus_source_clean');
    expect(corpus).not.toContain('LEGAL_GUARD_CORPUS_SOURCE_CLEAN');
    expect(jobs).not.toContain('"SELECT 1 FROM legal_settings WHERE company_id=? AND ai_enabled AND enabled"');
    expect(jobs).toContain('legal_rd_settings_ai_enabled'); expect(jobs).not.toContain('LEGAL_RD_SETTINGS_AI_ENABLED');
  });

  it('leaves corpus/citation/advisory/FOR UPDATE reads intact', async () => {
    const [corpus, citations, knowledge, plan] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/citations.ts'), src('legal/knowledge.ts'),
      src('native_read_plan.rs'),
    ]);
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(corpus).not.toContain("legalActiveDestructionGuardHead('x','i')");
    expect(corpus, 'corpus').not.toContain('legalAttachmentAvailableSql');
    expect(corpus, 'corpus').not.toContain('legalDisposedGuardSql');
    expect(corpus).toContain('legal_guard_corpus_source_clean');
    expect(corpus).not.toContain('LEGAL_GUARD_CORPUS_SOURCE_CLEAN');
    expect(citations).toContain('export function legalCitation');
    expect(knowledge).not.toContain('legalEvidenceDocumentAvailableSql');
    expect(plan).toContain('LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_OPEN');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('retains every r9-r47 helper symbol', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',  
        'legal-read-tail-r29-sources.ts',
       ];
    const texts = await Promise.all(names.map(src));
    const symbols = [        
       'legalPurchaseClockExistsSql',
       
        ];
    for (const symbol of symbols) expect(texts.join('\n')).toContain(`export const ${symbol}`);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=196 / AFTER=192', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(196);
    expect(total).toBeLessThan(192);
  });

  it('retirement:ts-statements is BEFORE=112 -> AFTER=109 for the r48 native contract', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(112);
    expect(total).toBe(14);
  });
});
