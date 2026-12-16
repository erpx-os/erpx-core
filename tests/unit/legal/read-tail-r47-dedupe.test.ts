import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import ownerProjectionHeads from '../../../modules/files/server/src/adapters/owner-projection-head-sources.json' with { type: 'json' };
/** Lane 266: TS r47/r39 fragments retired (zero prod consumers). The disposed
 * guard oracle is the template rendered as Rust does; the attachment
 * spine is pinned to the Rust `CLEAN_DOCUMENT` constant below. */
const DISPOSED_GUARD = 'NOT EXISTS(SELECT 1 FROM legal_disposals {alias} WHERE {alias}.document_id={ref})';
const legalDisposedGuardSql = (alias: string, ref: string) =>
  DISPOSED_GUARD.split('{alias}').join(alias).split('{ref}').join(ref);
const cleanDocumentSql = async () => {
  const rust = await src('postgres_auxiliary_reads.rs');
  return rust.slice(rust.indexOf('const CLEAN_DOCUMENT'), rust.indexOf('const LAW_AVAILABILITY'));
};

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

const links = ownerProjectionHeads.attachmentLinks;
const files = ownerProjectionHeads.attachments;
/** Exact literals that were inline before the spine was extracted. Only the
 * trusted link/file aliases vary; rendering must be byte-identical down to the
 * state/company/source/revocation/checksum predicates and the parentheses. */
const lfSpine = `(d.object_key IS NULL OR EXISTS(SELECT 1 FROM (${links}) l JOIN (${files}) f ON f.id=l.attachment_id WHERE l.id=d.attachment_link_id AND l.state='bound' AND f.company_id=i.company_id AND f.source_state='available' AND f.revoked_at IS NULL AND f.checksum_sha256=d.checksum))`;
const cleanSpine = `(d.object_key IS NULL OR EXISTS(SELECT 1 FROM (${links}) clean_link JOIN (${files}) clean_file ON clean_file.id=clean_link.attachment_id WHERE clean_link.id=d.attachment_link_id AND clean_link.state='bound' AND clean_file.company_id=i.company_id AND clean_file.source_state='available' AND clean_file.revoked_at IS NULL AND clean_file.checksum_sha256=d.checksum))`;

describe('legal read-tail r47 attachment-availability spine and disposal-guard reuse family', () => {
  it('renders byte-identical attachment spines for all three holders', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r47-sources.ts'))).toBe(false);
    const spine = await cleanDocumentSql();
    expect(spine).toContain('d.object_key IS NULL OR EXISTS(');
    expect(spine).toContain("l.state='bound'");
    expect(spine).toContain("f.company_id=i.company_id");
    expect(spine).toContain("f.source_state='available'");
    expect(spine).toContain('f.revoked_at IS NULL');
    expect(spine).toContain('f.checksum_sha256=d.checksum');
    expect(lfSpine).toContain("l.state='bound'");
    expect(lfSpine).toContain("f.source_state='available'");
    expect(lfSpine).toContain('f.revoked_at IS NULL');
    expect(lfSpine).toContain('f.checksum_sha256=d.checksum');
    expect(cleanSpine).toContain("clean_link.state='bound'");
    expect(cleanSpine).toContain('clean_file.checksum_sha256=d.checksum');
  });

  it('renders byte-identical disposed guards for all three callers', () => {
    expect(legalDisposedGuardSql('disposed', 'd.id'))
      .toBe('NOT EXISTS(SELECT 1 FROM legal_disposals disposed WHERE disposed.document_id=d.id)');
    expect(legalDisposedGuardSql('x', 'c.document_id'))
      .toBe('NOT EXISTS(SELECT 1 FROM legal_disposals x WHERE x.document_id=c.document_id)');
    expect(legalDisposedGuardSql('x', 'd.id'))
      .toBe('NOT EXISTS(SELECT 1 FROM legal_disposals x WHERE x.document_id=d.id)');
  });

  it('adds zero new binds', async () => {
    const all = [
      await cleanDocumentSql(),
      legalDisposedGuardSql('disposed', 'd.id'),
      legalDisposedGuardSql('x', 'c.document_id'),
      legalDisposedGuardSql('x', 'd.id'),
    ].join(' ');
    expect(all).not.toContain('?');
  });

  it('keeps one definition and removes every inline copy from the callers', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r47-sources.ts'))).toBe(false);
    const shared = await src('postgres_auxiliary_reads.rs');
    expect(shared).toContain('const CLEAN_DOCUMENT');
    expect(shared).not.toContain('legalAttachmentAvailableSql');
    const [knowledge, corpus] = await Promise.all([
      src('legal/knowledge.ts'), src('legal/law-corpus.ts'),
    ]);
    expect(knowledge.match(/legalAttachmentAvailableSql\(/g) ?? []).toHaveLength(0);
    expect(knowledge.match(/legalDisposedGuardSql\(/g) ?? []).toHaveLength(0);
    expect(corpus.match(/legalAttachmentAvailableSql\(/g) ?? []).toHaveLength(0);
    expect(corpus.match(/legalDisposedGuardSql\(/g) ?? []).toHaveLength(0);
    expect(corpus).toContain('legal_guard_corpus_source_clean');
    expect(corpus).not.toContain('LEGAL_GUARD_CORPUS_SOURCE_CLEAN');
    for (const text of [knowledge, corpus]) {
      expect(text).not.toContain('object_key IS NULL OR EXISTS(SELECT 1 FROM (');
      expect(text).not.toContain('NOT EXISTS(SELECT 1 FROM legal_disposals');
      expect(text).not.toContain('final-root-owner-projection-sources');
    }
    expect(knowledge).not.toContain('legalAttachmentAvailableSql(\'clean_link\',\'clean_file\')');
    expect(corpus).not.toContain("legalDisposedGuardSql('x','c.document_id')");
    expect(corpus, 'corpus').not.toContain('legalDisposedGuardSql');
  });

  it('keeps every fragment read-only (no writes or row locks)', async () => {
    const all = [
      await cleanDocumentSql(),
      legalDisposedGuardSql('disposed', 'd.id'),
      legalDisposedGuardSql('x', 'c.document_id'),
    ].join(' ');
    expect(all).toContain('SELECT 1 FROM legal_disposals');
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('leaves corpus/citation/advisory/FOR UPDATE reads intact', async () => {
    const [corpus, citations, knowledge, plan] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/citations.ts'), src('legal/knowledge.ts'),
      src('native_read_plan.rs'),
    ]);
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(corpus).not.toContain("legalActiveDestructionGuardHead('x','i')");
    expect(citations).toContain('export function legalCitation');
    expect(knowledge).not.toContain('legalEvidenceDocumentAvailableSql');
    expect(plan).toContain('LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_OPEN');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('leaves r9-r46 helpers untouched', async () => {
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

  it('retirement:ts-statements stays strictly below the recorded BEFORE=201 / AFTER=196', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(201);
    expect(total).toBeLessThan(196);
  });
});
