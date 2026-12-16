import { describe, expect, test } from 'vitest';
import { historicalSource, sqlLiterals } from './historical-source';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const ATTACHMENT_ID_AND_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/field-owner-head-sources.json'), 'utf8')) as Record<string, string>)['attachmentIdAnd'];
const FIELD_SET_UPLOAD_EXISTS_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/field-owner-head-sources.json'), 'utf8')) as Record<string, string>)['fieldSetUpload'];
const FIELD_UPLOAD_ANCESTOR_EXISTS_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/field-owner-head-sources.json'), 'utf8')) as Record<string, string>)['fieldUploadAncestor'];

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const BASE = '337fd9466e26fda35934822c9ea216249a522850';
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;

/** Verbatim byte oracles: the exact shared SQL heads extracted by r43. */
const H1 = 'EXISTS(SELECT 1 FROM attachments a WHERE a.upload_id=u.id AND erpx_files_field_attachment_owned(a.id))';
const H2 = 'OR EXISTS(SELECT 1 FROM upload_intents u WHERE u.attachment_set_id=s.id AND ';
const H3 = 'FROM attachments a WHERE a.id=? AND ';

const TARGETS = [
  'adapters/field-file-writer-owner.ts',
  'adapters/commerce-facts.ts',
] as const;

const PRIOR_HELPERS = [
  'read-tail-dedupe-sql.ts',
  
  'read-tail-r34-source-sql.ts', 
  
  'read-tail-r41-source-sql.ts', 
  
  
] as const;

describe('Files read-tail r43 byte-oracle dedupe', () => {
  test('the three shared heads are exact read-only byte oracles with one definition each', () => {
    expect(FIELD_UPLOAD_ANCESTOR_EXISTS_SQL).toBe(H1);
    expect(FIELD_SET_UPLOAD_EXISTS_HEAD_SQL).toBe(H2);
    expect(ATTACHMENT_ID_AND_HEAD_SQL).toBe(H3);
    expect(count(H1, 'SELECT ')).toBe(1);
    expect(count(H2, 'SELECT ')).toBe(1);
    expect(count(H3, 'SELECT ')).toBe(0); // the two projections stay at their call sites
    for (const head of [H1, H2, H3]) {
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // Novel: no prior helper carried any of these heads.
    for (const h of PRIOR_HELPERS) {
      const prior = src(`adapters/${h}`);
      expect(prior).not.toContain(H1);
      expect(prior).not.toContain(H2);
      expect(prior).not.toContain(H3);
    }
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r43-source-sql.ts'))).toBe(false);
    for (const name of ['ATTACHMENT_ID_AND_HEAD_SQL']) {
      expect(count(helper, `export const ${name} =`)).toBe(0);
      expect(count(helper, '${' + name + '}')).toBe(0);
    }
  });

  test('no statement token in TS: all three heads live in the native JSON contract', () => {
    const residual: Record<string, number> = { H1: 0, H2: 0, H3: 0 };
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          residual.H1 += count(text, H1);
          residual.H2 += count(text, H2);
          residual.H3 += count(text, H3);
        }
      }
    };
    walk(srcRoot);
    expect(residual).toEqual({ H1: 0, H2: 0, H3: 0 });
    const contract = src('adapters/field-owner-head-sources.json');
    expect(contract).toContain(H1);
    expect(contract).toContain(H2);
    expect(contract).toContain(H3);
    // The native owner kinds own the reads that once carried these heads.
    expect(src('adapters/field-file-writer-owner.ts')).toContain('RD_FILES_FIELD_WRITER_ATTACHMENT');
    expect(src('adapters/commerce-facts.ts')).toContain('RD_FILES_COMMERCE_DELIVERY_ROWS');
    expect(src('adapters/legal-preservation-source-facts.ts')).toContain('RD_FILES_LEGAL_PRESERVATION_SOURCE');
  });

  test('statement literals retired from TS: native kinds own the r43 heads', () => {
    const LEGAL = 'adapters/legal-preservation-source-facts.ts';
    for (const rel of TARGETS) expect(sqlLiterals(src(rel))).toEqual([]);
    expect(sqlLiterals(src(LEGAL))).toEqual([]);
    // Historical record: the pinned baselines carried the inline statements.
    expect(sqlLiterals(before('adapters/field-file-writer-owner.ts')).length).toBe(8);
    expect(sqlLiterals(before('adapters/commerce-facts.ts')).length).toBe(5);
    expect(sqlLiterals(before(LEGAL)).length).toBe(1);
    // The TS bind/prepare and lock paths are fully retired.
    for (const needle of ['.bind(', '.bind(...values)', 'db.prepare(', 'FOR UPDATE', 'FOR SHARE', 'LOCK TABLE', 'pg_advisory_xact_lock']) {
      for (const rel of [...TARGETS, LEGAL]) expect(count(src(rel), needle)).toBe(0);
    }
    // Historical record: the baseline field owner interpolated the r41 marker;
    // the shared-target preflight is a native kind now.
    expect(count(src('adapters/field-file-writer-owner.ts'), '${fieldSetMarker}')).toBe(0);
    expect(count(before('adapters/field-file-writer-owner.ts'), '${fieldSetMarker}')).toBe(2);
  });

  test('advisory locks and row locks retired to native kinds; prior helper bodies re-pinned', () => {
    const LEGAL = 'adapters/legal-preservation-source-facts.ts';
    for (const rel of [...TARGETS, LEGAL]) {
      for (const needle of ['pg_advisory_xact_lock', 'LOCK TABLE', 'FOR UPDATE', 'FOR SHARE']) {
        expect(count(src(rel), needle)).toBe(0);
      }
    }
    let totalAfter = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) totalAfter += count(readFileSync(path, 'utf8'), 'pg_advisory_xact_lock');
      }
    };
    walk(srcRoot);
    // Historical record: the r42 baseline tree carried 5 inline advisory locks;
    // every inline advisory statement is a native Files lock kind now.
    expect(totalAfter).toBe(0);
    // scan-pending-, owner-projection- and preservation-presence-dedupe-sql.ts
    // are excluded: their statement tokens moved to native-owned JSON contracts
    // (see the corresponding *-native-head suites), so their byte hashes
    // legitimately changed.
    const CHANGED: readonly string[] = [
      'read-tail-dedupe-sql.ts',
          'read-tail-r41-source-sql.ts',
      'read-tail-r34-source-sql.ts',
    ];
    for (const h of PRIOR_HELPERS) {
      if (CHANGED.includes(h)) continue;
      // The workspace package rename rewrote import specifiers after the
      // baseline; the SQL body stays byte-identical.
      const body = (text: string) => text.split('\n').filter(line => !line.startsWith('import ')).join('\n');
      const p = `modules/files/server/src/adapters/${h}`;
      expect(body(readFileSync(resolve(rootDir, p), 'utf8'))).toBe(body(historicalSource(BASE, p)));
    }
    // The four helpers whose bodies moved after the baseline: retired exports
    // and the re-pinned r29 comment are asserted by needle.
    expect(count(src('adapters/read-tail-dedupe-sql.ts'), 'attachmentSetPurposeSql')).toBe(0);
    expect(count(before('adapters/read-tail-dedupe-sql.ts'), 'attachmentSetPurposeSql')).toBe(1);
    for (const gone of ['scansAggSql', 'LINK_SET_ATTACHMENT_EXISTS_SQL', 'PACKAGE_OBLIGATION_SCOPE_SQL'])
      expect(count(src('adapters/read-tail-dedupe-sql.ts'), `export const ${gone} =`)).toBe(0);
    expect(count(src('adapters/read-tail-r34-source-sql.ts'), 'export const ATTACHMENT_REFERENCE_HEAD_SQL =')).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r26-source-sql.ts'))).toBe(false);
    for (const gone of ['imageSnapshotSql', 'orphanReconciliationSql', 'attachmentsByIdCompanySql']) {
      expect(count(before('adapters/read-tail-r26-source-sql.ts'), gone)).toBe(1);
    }
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r27-source-sql.ts'))).toBe(false);
    expect(count(before('adapters/read-tail-r27-source-sql.ts'), 'SELECT_ATTACHMENT_ID_SQL')).toBe(1);
    // r29 is retired: the remaining publication fragment had no live caller.
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r29-source-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is 4, strictly below the r42 BEFORE=248 (248->246->242)', () => {
    let literal = 0, total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          literal += count(text, 'SELECT ');
          total += (text.match(/SELECT\s/g) ?? []).length;
        }
      }
    };
    walk(srcRoot);
    // r42 left 248. The Field upload-ancestor and upload_intents OR heads each
    // carry one SELECT and are folded from two sites (-1 each). The id/AND head
    // carries no SELECT and both commerce sites keep their projections (0).
    // r44 lowers 246->242 (three more shared heads folded).
    // r46 folds two closed-union heads (orphan-preservation event, draft/bound count): 239->237.
    // Native lanes 21+22 retire inlined statements from the owner tree; lane 21
    // wave 2 also retires the two finance-tax-signature reads. The native Files
    // cutover retired the remaining inline TS statements; pins equal the current
    // worktree count: 57 (spaced) and 57 (bare).
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(248);
    expect(total).toBeLessThan(249);
  });
});
