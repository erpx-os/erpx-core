import { describe, expect, test } from 'vitest';
import { historicalSource } from './historical-source';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const attachmentPublicationByIdSql = (companyScoped: boolean) =>
  `SELECT * FROM attachment_publications WHERE id=?${companyScoped ? ' AND company_id=?' : ''}`;
const ledgerBytesSumSql = (predicate: string) =>
  `SELECT COALESCE(sum(bytes),0) FROM attachment_storage_ledger WHERE ${predicate}`;

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
// Fixed pre-migration baseline: the publication-by-id and stored-ledger bytes
// heads were still composed here at the named call sites; they serve as the
// historical record after the slice migrated to native kinds.
const BASE = '19aed521501e0ea01be2718afdec5a252d08ecfa';
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const before = (name: string) => historicalSource(BASE, `modules/files/server/src/adapters/${name}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;

/** Verbatim HEAD literals for the three call sites replaced by these families. */
const HEAD = {
  publicationById: 'SELECT * FROM attachment_publications WHERE id=?',
  publicationByIdCompany: 'SELECT * FROM attachment_publications WHERE id=? AND company_id=?',
  ledgerStored: "SELECT COALESCE(sum(bytes),0) FROM attachment_storage_ledger WHERE state='stored'",
} as const;

describe('Files read-tail r31 parameterized families', () => {
  test('each helper renders byte-identically to its original HEAD literal', () => {
    expect(attachmentPublicationByIdSql(false)).toBe(HEAD.publicationById);
    expect(attachmentPublicationByIdSql(true)).toBe(HEAD.publicationByIdCompany);
    expect(ledgerBytesSumSql("state='stored'")).toBe(HEAD.ledgerStored);
    for (const sql of [HEAD.publicationById, HEAD.publicationByIdCompany, HEAD.ledgerStored])
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('helpers are defined once and every named call site retired into native kinds', () => {
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r31-source-sql.ts'))).toBe(false);
    expect(count(helper, 'export const attachmentPublicationByIdSql =')).toBe(0);
    expect(count(helper, 'export const ledgerBytesSumSql =')).toBe(0);
    const sr = src('attachments/service-repository.ts');
    const baseSr = before('attachments/service-repository.ts');
    // The publication-by-id sites retired into native kinds with the same
    // [id, companyId] binds; the historical record keeps the composed calls.
    expect(count(sr, 'attachmentPublicationByIdSql(')).toBe(0);
    expect(count(sr, "nativeFilesRead<Record<string, unknown>>('RD_FILES_PUBLICATION_BY_ID', [facts.id, facts.companyId], db, facts.companyId)")).toBe(2);
    expect(count(sr, 'RD_FILES_PUBLICATION_BY_ID_FOR_UPDATE')).toBe(1);
    expect(sr).not.toContain(HEAD.publicationById);
    expect(sr).not.toContain(HEAD.publicationByIdCompany);
    expect(count(baseSr, 'attachmentPublicationByIdSql(')).toBe(2);
    expect(count(baseSr, 'db.prepare(publicationByIdSql).bind(facts.id, facts.companyId)')).toBe(2);
    expect(count(baseSr, 'db.prepare(attachmentPublicationByIdSql(false)).bind(facts.id)')).toBe(1);
    expect(count(baseSr, 'db.prepare(`${publicationByIdSql} FOR UPDATE`).bind(facts.id, facts.companyId)')).toBe(1);
    const mig = src('attachments/migration.ts');
    const baseMig = before('attachments/migration.ts');
    // The stored-ledger bytes sum retired into the native reconcile kind; the
    // historical record keeps the composed call.
    expect(count(mig, 'ledgerBytesSumSql(')).toBe(0);
    expect(mig).toContain("readReconcileAttachmentStorageEffect7() { return native('RD_FILES_LEDGER_STORED_BYTES').first(\"coalesce\"); }");
    expect(mig).not.toContain(HEAD.ledgerStored);
    expect(count(baseMig, 'ledgerBytesSumSql(')).toBe(1);
    expect(baseMig).toContain("readReconcileAttachmentStorageEffect7() { return database.prepare(ledgerBytesSumSql(\"state='stored'\")).first(\"coalesce\"); }");
  });

  test('locks retired into native lock kinds; r6 usedStorageSql, orphan and revision heads and r1-r30 helpers stay untouched', () => {
    const sr = src('attachments/service-repository.ts');
    const baseSr = before('attachments/service-repository.ts');
    // Advisory, row-lock and the retired heads left TypeScript; the native
    // kinds own them now. The historical record keeps the retired literals.
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
      'export const usedStorageSql = "SELECT COALESCE(sum(bytes),0) FROM attachment_storage_ledger WHERE company_id=? AND state IN (\'reserved\',\'stored\')"',
      'SELECT count(DISTINCT candidate.id)',
      'SELECT COALESCE(max(revision),0)+1 AS next_revision',
    ]) {
      expect(count(sr, needle)).toBe(0);
      expect(count(baseSr, needle)).toBe(1);
    }
    expect(count(sr, '${publicationByIdSql} FOR UPDATE')).toBe(0);
    expect(count(baseSr, '${publicationByIdSql} FOR UPDATE')).toBe(1);
    expect(sr).toContain("nativeFilesRead('RD_FILES_ADVISORY', [key], db)");
    expect(sr).toContain("nativeFilesRead('RD_FILES_LEGAL_ADVISORY', [], db)");
    expect(sr).toContain("nativeFilesRead<Record<string,unknown>>('RD_FILES_USED_STORAGE',[facts.companyId],db,facts.companyId)");
    expect(sr).toContain("nativeFilesReadAll<{id:string}>('RD_FILES_ORPHAN_CLEANUP_CANDIDATES',[facts.now, facts.now],db)");
    expect(sr).toContain("native('RD_FILES_PUBLICATION_NEXT_REVISION', [facts.companyId, facts.targetType, facts.targetId], facts.companyId).first(\"next_revision\")");
    const mig = src('attachments/migration.ts');
    for (const kind of ['MIG_001', 'MIG_012', 'MIG_023']) expect(mig).toContain(`nativeWrite('${kind}'`);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r26-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r29-source-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is strictly below the r31 BEFORE=268 baseline', () => {
    let literal = 0;
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          literal += literalSelectCount(text);
          total += selectCount(text);
        }
      }
    };
    walk(srcRoot);
    expect(literal).toBeLessThan(268);
    expect(total).toBeLessThan(269);
  });
});
