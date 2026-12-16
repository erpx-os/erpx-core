import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { historicalSource, sqlLiterals } from './historical-source';

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
// Fixed pre-removal baseline: the Social cleanup witness adapter, renderer
// and shared locks still lived in TypeScript; they remain historical records.
const BASE = '5e1d15fcb83f406603095fcb7babb4a67da04b70';
const before = (name: string) => historicalSource(BASE, `modules/files/server/src/${name}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const rust = () => readFileSync(resolve(srcRoot, 'domain', 'files_wave1b.rs'), 'utf8');

const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;
const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;

describe('Files Social upload cleanup retirement', () => {
  test('removes the TypeScript witness adapter, SQL helper, and package exports', () => {
    for (const file of [
      'adapters/social-upload-cleanup.ts',
      'adapters/social-upload-cleanup-rows-sql.ts',
      'public/social-upload-cleanup.ts',
    ]) expect(existsSync(resolve(srcRoot, file))).toBe(false);
    expect(readFileSync(resolve(srcRoot, '../package.json'), 'utf8')).not.toContain('social-upload-cleanup');

    // The removed cleanup transaction has no replacement owner port. Its
    // exact renderer, nine witness calls and table lock remain BASE records.
    const cleanup = before('adapters/social-upload-cleanup.ts');
    const helper = before('adapters/social-upload-cleanup-rows-sql.ts');
    expect(sqlLiterals(cleanup)).toHaveLength(2);
    expect(sqlLiterals(helper)).toEqual([
      "`COALESCE((SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${orderBy}) FROM ${from} ${alias}${where ? ` WHERE ${where}` : ''}),'[]'::jsonb)`",
    ]);
    expect(count(cleanup, '${jsonbRowsSql(')).toBe(9);
    expect(count(cleanup, 'LOCK TABLE attachments,upload_intents,attachment_links,attachment_sets,attachment_events,attachment_publications,audit_events IN SHARE ROW EXCLUSIVE MODE')).toBe(1);
  });

  test('shared advisory and set locks use exact native kinds', () => {
    const sr = src('attachments/service-repository.ts');
    const base = before('adapters/attachments/service-repository.ts');
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
      'SELECT count(DISTINCT candidate.id)',
    ]) {
      expect(count(sr, needle)).toBe(0);
      expect(count(base, needle)).toBe(1);
    }
    expect(sqlLiterals(sr)).toEqual([]);
    expect(sqlLiterals(base)).toHaveLength(62);

    expect(count(sr, "'RD_FILES_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_LEGAL_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_SET_LOCK'")).toBe(2);
    expect(count(sr, "'RD_FILES_SET_BY_ID_FOR_UPDATE'")).toBe(1);
    expect(count(sr, "'RD_FILES_DRAFT_SET_COUNT'")).toBe(1);
    for (const kind of [
      'RD_FILES_ADVISORY',
      'RD_FILES_LEGAL_ADVISORY',
      'RD_FILES_SET_LOCK',
      'RD_FILES_SET_BY_ID_FOR_UPDATE',
      'RD_FILES_DRAFT_SET_COUNT',
    ]) expect(count(rust(), `pub const ${kind}: &str = "${kind}";`)).toBe(1);

    // Exact native lock literals replace the retired TypeScript lock SQL.
    expect(rust()).toContain('const SQL_RD_FILES_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";');
    expect(rust()).toContain('const SQL_RD_FILES_LEGAL_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended(\'legal-files\',0))";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_LOCK: &str = "SELECT state FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_BY_ID_FOR_UPDATE: &str = "SELECT * FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');
    expect(count(rust(), 'SELECT count(DISTINCT candidate.id)')).toBe(1);

    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/commerce-delivery-dedupe-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements stays strictly below the r24 BEFORE=300 baseline', () => {
    let total = 0;
    let literal = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          total += selectCount(text);
          literal += literalSelectCount(text);
        }
      }
    };
    walk(srcRoot);
    expect(literal).toBeLessThan(300);
    expect(total).toBeLessThan(301);
  });
});
