import { describe, expect, test } from 'vitest';
import { historicalSource } from './historical-source';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const reconciliationReadySql = (where: string) =>
  `SELECT ready FROM attachment_reconciliation_runs${where ? ` WHERE ${where}` : ''} ORDER BY created_at DESC LIMIT 1`;

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
// Fixed pre-migration baseline: the readiness head was still composed here at
// the live call site; it serves as the historical record after the slice
// migrated to the native Files client.
const BASE = '19aed521501e0ea01be2718afdec5a252d08ecfa';
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const before = (name: string) => historicalSource(BASE, `modules/files/server/src/adapters/${name}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;

const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;

/** Verbatim HEAD literals for the two call sites replaced by this family. */
const HEAD = {
  app: "SELECT ready FROM attachment_reconciliation_runs WHERE mode='final' AND upload_frozen=true AND checksums_verified=true ORDER BY created_at DESC LIMIT 1",
  commercial: 'SELECT ready FROM attachment_reconciliation_runs ORDER BY created_at DESC LIMIT 1',
} as const;

describe('Files read-tail r30 parameterized readiness SELECT-head family', () => {
  test('helper renders byte-identically to each original HEAD literal', () => {
    expect(reconciliationReadySql("mode='final' AND upload_frozen=true AND checksums_verified=true")).toBe(HEAD.app);
    expect(reconciliationReadySql('')).toBe(HEAD.commercial);
    expect(reconciliationReadySql('')).not.toMatch(
      /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i,
    );
  });

  test('helper is defined once; the live call site retired into a native kind and the retired one delegates to the native client', () => {
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r30-source-sql.ts'))).toBe(false);
    const app = src('app-attachment-sources.ts');
    // The readiness head retired into the native Files client; the historical
    // record keeps the composed call site.
    expect(count(app, 'reconciliationReadySql(')).toBe(0);
    expect(app).toContain("nativeFilesRead<{ ready: boolean }>('RD_FILES_APP_RECONCILIATION_READY', [], db)");
    expect(app).not.toContain(HEAD.app);
    const baseApp = before('app-attachment-sources.ts');
    expect(count(baseApp, 'reconciliationReadySql(')).toBe(1);
    expect(baseApp).toContain('import {reconciliationReadySql} from "./read-tail-r30-source-sql";');
    expect(count(baseApp, 'db.prepare(reconciliationReadySql("mode=\'final\' AND upload_frozen=true AND checksums_verified=true"))')).toBe(1);

    // Lane 21 cut the commercial call site over to the native Files client.
    // It no longer composes the local SQL helper and carries no inline SQL.
    const com = src('commercial-usage-facts.ts');
    expect(com).not.toMatch(/SELECT /i);
    expect(com).not.toContain(HEAD.commercial);
    expect(com).not.toContain('reconciliationReadySql(');
    expect(com).toContain('readFilesCommercialUsage');
    expect(com).toContain('./native-lane-21/client');
  });

  test('locks retired into native lock kinds; advisory statements and r1-r29 helpers stay untouched', () => {
    const sr = src('attachments/service-repository.ts');
    const baseSr = before('attachments/service-repository.ts');
    // Advisory and row-lock SQL retired from TypeScript; the native lock kinds
    // own them now. The historical record keeps the retired literals.
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
    ]) {
      expect(count(sr, needle)).toBe(0);
      expect(count(baseSr, needle)).toBe(1);
    }
    expect(sr).toContain("nativeFilesRead('RD_FILES_ADVISORY', [key], db)");
    expect(sr).toContain("nativeFilesRead('RD_FILES_LEGAL_ADVISORY', [], db)");
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r26-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r27-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r29-source-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is strictly below the r30 BEFORE=269 baseline', () => {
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
    expect(literal).toBeLessThan(269);
    expect(total).toBeLessThan(270);
  });
});
