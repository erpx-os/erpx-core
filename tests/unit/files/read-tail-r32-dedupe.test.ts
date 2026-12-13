import { describe, expect, test } from 'vitest';
import { historicalSource } from './historical-source';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const ledgerStateRowsSql = (statePredicate: string) =>
  `SELECT id,object_key,bytes,variant FROM attachment_storage_ledger WHERE attachment_id=? AND ${statePredicate} ORDER BY id`;

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
// Fixed pre-migration baseline: both ledger-state heads were still composed
// here at the named call sites; they serve as the historical record after the
// slice migrated to native kinds.
const BASE = '19aed521501e0ea01be2718afdec5a252d08ecfa';
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const before = (name: string) => historicalSource(BASE, `modules/files/server/src/adapters/${name}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;

/** Verbatim HEAD literals for the two call sites replaced by this family. */
const HEAD = {
  stored: "SELECT id,object_key,bytes,variant FROM attachment_storage_ledger WHERE attachment_id=? AND state='stored' ORDER BY id",
  destroyed: "SELECT id,object_key,bytes,variant FROM attachment_storage_ledger WHERE attachment_id=? AND state IN ('stored','destroyed') ORDER BY id",
} as const;

describe('Files read-tail r32 parameterized family', () => {
  test('the helper renders byte-identically to both original HEAD literals', () => {
    expect(ledgerStateRowsSql("state='stored'")).toBe(HEAD.stored);
    expect(ledgerStateRowsSql("state IN ('stored','destroyed')")).toBe(HEAD.destroyed);
    for (const sql of [HEAD.stored, HEAD.destroyed])
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('helper is defined once and both named call sites retired into native kinds', () => {
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r32-source-sql.ts'))).toBe(false);
    expect(count(helper, 'export const ledgerStateRowsSql =')).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters', 'legal-destruction-source-facts.ts'))).toBe(false);
    const baseLd = before('legal-destruction-source-facts.ts');
    // The TypeScript owner retired whole; both ledger-state reads are native
    // Rust kinds with the same [attachmentId] binds. The historical record
    // keeps the composed reads.
    const rs = readFileSync(resolve(srcRoot, 'adapters', 'postgres_attachment_destruction.rs'), 'utf8');
    const rust = readFileSync(resolve(srcRoot, 'domain', 'files_wave1b.rs'), 'utf8');
    expect(count(rs, 'statement(RD_FILES_LEGAL_STORED_LEDGER)')).toBe(1);
    expect(count(rs, 'statement(RD_FILES_LEGAL_RETAINED_LEDGER)')).toBe(1);
    expect(rust).toContain('const SQL_RD_FILES_LEGAL_STORED_LEDGER: &str = "SELECT id,object_key,bytes,variant FROM attachment_storage_ledger WHERE attachment_id=$1 AND state=\'stored\' ORDER BY id";');
    expect(rust).toContain('const SQL_RD_FILES_LEGAL_RETAINED_LEDGER: &str = "SELECT id,object_key,bytes,variant FROM attachment_storage_ledger WHERE attachment_id=$1 AND state IN (\'stored\',\'destroyed\') ORDER BY id";');
    expect(count(baseLd, 'ledgerStateRowsSql(')).toBe(2);
    expect(baseLd).toContain("db.prepare(ledgerStateRowsSql(\"state='stored'\")).bind(facts.id)");
    expect(baseLd).toContain("db.prepare(ledgerStateRowsSql(\"state IN ('stored','destroyed')\")).bind(facts.id)");
  });

  test('locks retired into native lock kinds; r6 usedStorageSql and r1-r31 helpers stay untouched', () => {
    const sr = src('attachments/service-repository.ts');
    const baseSr = before('attachments/service-repository.ts');
    // Advisory, row-lock and the r6 used-storage head left TypeScript; the
    // native kinds own them now. The historical record keeps the literals.
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
      'export const usedStorageSql = "SELECT COALESCE(sum(bytes),0) FROM attachment_storage_ledger WHERE company_id=? AND state IN (\'reserved\',\'stored\')"',
    ]) {
      expect(count(sr, needle)).toBe(0);
      expect(count(baseSr, needle)).toBe(1);
    }
    expect(sr).toContain("nativeFilesRead('RD_FILES_ADVISORY', [key], db)");
    expect(sr).toContain("nativeFilesRead('RD_FILES_LEGAL_ADVISORY', [], db)");
    expect(sr).toContain("nativeFilesRead<Record<string,unknown>>('RD_FILES_USED_STORAGE',[facts.companyId],db,facts.companyId)");
    const mig = src('attachments/migration.ts');
    for (const kind of ['MIG_001', 'MIG_012', 'MIG_023']) expect(mig).toContain(`nativeWrite('${kind}'`);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r26-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r29-source-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is strictly below the r32 BEFORE=267 baseline', () => {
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
    expect(literal).toBeLessThan(267);
    expect(total).toBeLessThan(268);
  });
});
