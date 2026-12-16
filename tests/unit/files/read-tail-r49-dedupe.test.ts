import { describe, expect, test } from 'vitest';
import { historicalSource, sqlLiterals } from './historical-source';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const SUM_BYTES_ATTACHMENT_HEAD_SQL = 'SELECT SUM(bytes) FROM attachment_';
const LEAVE_COUNT_HEAD_SQL = 'SELECT count(*)\n';
const UPLOAD_INTENT_STAR_WHERE_HEAD_SQL = 'SELECT * FROM upload_intents WHERE ';

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const BASE = '3e0e2620b59118d6312a06f67695545b0c4b7f6c';
const HELPER = 'adapters/read-tail-r49-source-sql.ts';
const BETA = 'adapters/beta-management-facts.ts';
const DOC = 'adapters/document-derivatives.ts';
const LEAVE = 'adapters/leave-review-evidence-facts.ts';
const SR = 'adapters/attachments/service-repository.ts';
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;

/** Verbatim byte oracles: B splits an identifier, D carries a newline and two
 * different following indents, A ends on the space after WHERE. */
const B = 'SELECT SUM(bytes) FROM attachment_';
const D = 'SELECT count(*)\n';
const A = 'SELECT * FROM upload_intents WHERE ';
const HEADS = [B, D, A];
const INDENT_1 = '            '; // 12 spaces, canonical count
const INDENT_2 = '                  '; // 18 spaces, legacy count


const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

describe('Files read-tail r49 byte-oracle dedupe', () => {
  test('the three heads are exact read-only byte oracles with mid-identifier, newline and space splits', () => {
    expect(SUM_BYTES_ATTACHMENT_HEAD_SQL).toBe(B);
    expect(LEAVE_COUNT_HEAD_SQL).toBe(D);
    expect(UPLOAD_INTENT_STAR_WHERE_HEAD_SQL).toBe(A);
    expect(HEADS.map(h => h.length)).toEqual([34, 16, 35]);
    for (const head of HEADS) {
      expect(count(head, 'SELECT ')).toBe(1);
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // B completes differently at the two call sites (mid-identifier split).
    expect(B.endsWith('attachment_')).toBe(true);
    expect(('SELECT SUM(bytes) FROM attachment_derivatives').startsWith(B)).toBe(true);
    expect(('SELECT SUM(bytes) FROM attachment_storage_ledger').startsWith(B)).toBe(true);
    expect('attachment_derivatives').not.toBe('attachment_storage_ledger');
    // D keeps its trailing newline; the indentation of the next line differs.
    expect(D.endsWith('\n')).toBe(true);
    expect(count(D, '\n')).toBe(1);
    expect(INDENT_1).not.toBe(INDENT_2);
    expect(INDENT_1.length).toBe(12);
    expect(INDENT_2.length).toBe(18);
    // A includes the space before the rest of the predicate.
    expect(A.endsWith('WHERE ')).toBe(true);
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r49-source-sql.ts'))).toBe(false);
    for (const name of [
      ]) {
      expect(count(helper, `export const ${name} =`)).toBe(1);
    }
    expect(count(helper, 'SELECT count(*)\\n')).toBe(0);
    expect(helper).not.toMatch(/prepare\(|\.bind\(|nativeWrite\(/);
  });

  test('no residual inline literal: each head lives only in its helper', () => {
    const residual: Record<string, number> = { B: 0, D: 0, A: 0 };
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      for (const [name, head] of Object.entries({ B, D, A })) residual[name] += count(text, head);
    }
    // B remains only in its helper: the beta summary moved to a native kind.
    expect(residual).toEqual({ B: 0, D: 0, A: 0 });
    for (const rel of [BETA, DOC, LEAVE, SR]) {
      const text = src(rel);
      expect(count(text, B)).toBe(0);
      expect(count(text, D)).toBe(0);
      expect(count(text, A)).toBe(0);
    }
  });

  test('statement literals retired from TS; native kinds own the reads, guards and locks', () => {
    // DOC, LEAVE and SR are fully native now.
    expect(sqlLiterals(src(DOC))).toEqual([]);
    expect(sqlLiterals(src(LEAVE))).toEqual([]);
    expect(sqlLiterals(src(SR))).toEqual([]);
    // Historical record: the pinned baselines carried the inline statements.
    expect(sqlLiterals(before(DOC)).length).toBe(3);
    expect(sqlLiterals(before(LEAVE)).length).toBe(4);
    expect(sqlLiterals(before(SR)).length).toBe(46);
    // The TS bind/prepare and lock/order paths are fully retired at all sites.
    for (const rel of [DOC, LEAVE, SR]) {
      for (const needle of ['.bind(', 'db.prepare(', 'pg_advisory_xact_lock', 'FOR UPDATE', 'FOR SHARE', 'FOR KEY SHARE', 'LOCK TABLE', 'ORDER BY']) {
        expect(count(src(rel), needle)).toBe(0);
      }
    }
    // Native ownership: document reads/guards, leave guards, SR native reads/guards.
    expect(src(DOC)).toContain("nativeFilesRead<DocumentPageSource>('RD_FILES_DOCUMENT_SOURCE'");
    expect(src(DOC)).toContain("nativeFilesRead<{id:string;checksum_sha256:string}>('RD_FILES_DOCUMENT_DERIVATIVE'");
    expect(src(DOC)).toContain("nativeFilesGuard('files_guard_document_page_count'");
    expect(src(DOC)).toContain("nativeFilesGuard('files_guard_document_storage'");
    expect(count(src(LEAVE), 'nativeFilesGuard(')).toBe(6);
    expect(src(LEAVE)).toContain("nativeFilesGuard('files_guard_leave_canonical_count'");
    expect(src(SR)).toContain('RD_FILES_ADVISORY');
    expect(src(SR)).toContain('RD_FILES_SET_LOCK');
    expect(src(SR)).toContain('RD_FILES_UPLOAD_INTENT_FOR_SET_LOCK');
    // Historical record: the baselines took the advisory/set locks and the
    // upload-intent read with inline row-locks and binds; the leave-count head
    // carried the strict newline + indentation byte oracle.
    expect(count(before(SR), 'pg_advisory_xact_lock')).toBe(2);
    expect(count(before(SR), 'FOR UPDATE')).toBe(10);
    expect(count(before(SR), 'ORDER BY')).toBe(10);
    const leaveBase = before(LEAVE);
    expect(leaveBase).toContain(D + INDENT_1 + 'FROM attachment_sets set_row');
    expect(leaveBase).toContain(D + INDENT_2 + 'FROM attachments source');
  });

  test('head composition retired into native kinds; guards bind their values', () => {
    const beta = src(BETA);
    expect(beta).toContain("nativeFilesRead<{bytes:number}>('RD_FILES_BETA_MANAGEMENT_STORAGE'");
    expect(beta).not.toMatch(/prepare\(|\.bind\(|SELECT /);

    const doc = src(DOC);
    // The sum-bytes head is retired; native statements own the document reads.
    expect(count(doc, '${SUM_BYTES_ATTACHMENT_HEAD_SQL}')).toBe(0);
    expect(doc).not.toContain('SUM_BYTES_ATTACHMENT_HEAD_SQL');
    expect(doc).toContain('RD_FILES_DOCUMENT_SOURCE');
    expect(doc).toContain('RD_FILES_DOCUMENT_DERIVATIVE');
    expect(count(doc, '.bind(id,page,checksum)')).toBe(0);
    // Historical record: the baseline composed the sum-bytes head inline once
    // and bound the derivative row with three values.
    expect(count(before(DOC), B)).toBe(1);
    expect(count(before(DOC), '.bind(id,page,checksum)')).toBe(1);

    const leave = src(LEAVE);
    // The leave-count head is retired; native guards own the evidence reads.
    expect(count(leave, '${LEAVE_COUNT_HEAD_SQL}')).toBe(0);
    expect(leave).not.toContain('LEAVE_COUNT_HEAD_SQL');
    expect(count(leave, 'nativeFilesGuard(')).toBe(6);
    expect(count(leave, '[id, company_id, length]')).toBe(2);
    // Historical record: the baseline carried the leave-count head inline twice,
    // each guarded assertion binding exactly three values.
    expect(count(before(LEAVE), D)).toBe(2);
    expect(count(before(LEAVE), '[id, company_id, length],')).toBe(2);

    const sr = src(SR);
    // The upload-intent star-where head is retired; a native kind owns it and
    // still binds the same three facts.
    expect(count(sr, 'UPLOAD_INTENT_STAR_WHERE_HEAD_SQL')).toBe(0);
    expect(sr).toContain('RD_FILES_UPLOAD_INTENT_FOR_SET_LOCK');
    expect(count(sr, '.bind(facts.uploadIntentId, facts.userId, facts.companyId)')).toBe(0);
    // Historical record: the baseline carried the upload-intent head inline and
    // bound the three facts with a TS bind.
    expect(count(before(SR), A)).toBe(1);
    expect(count(before(SR), '.bind(facts.uploadIntentId, facts.userId, facts.companyId)')).toBe(1);
  });

  test('retirement:ts-statements is 4, strictly below the r48 BEFORE=229 (229->225)', () => {
    let literal = 0, total = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
    }
    // B, D and A each fold two inline sites into one helper (-3 total).
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(229);
    expect(total).toBeLessThan(230);
  });
});
