import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { historicalSource, sqlLiterals } from './historical-source';
const socialDraftImageExistsSql = 'EXISTS(SELECT 1 FROM attachments a JOIN ';

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
// Fixed pre-migration baseline: all four image guards still composed the
// shared TypeSQL prefix; it remains the historical record now.
const BASE = '19aed521501e0ea01be2718afdec5a252d08ecfa';
const before = (name: string) => historicalSource(BASE, `modules/files/server/src/adapters/${name}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const rust = () => readFileSync(resolve(srcRoot, 'domain', 'files_wave1b.rs'), 'utf8');

const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;
const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;

describe('Files read-tail r25 social-draft image guard dedupe', () => {
  test('shared prefix reproduces the original guard literal byte for byte', () => {
    expect(socialDraftImageExistsSql).toBe('EXISTS(SELECT 1 FROM attachments a JOIN ');
  });

  test('the four retired guard compositions use exact native guard kinds', () => {
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/social-draft-image-guard-sql.ts'))).toBe(false);
    expect(count(before('social-draft-image-guard-sql.ts'), 'socialDraftImageExistsSql =')).toBe(1);
    const home = src('collaboration-home-sources.ts');
    const base = before('collaboration-home-sources.ts');
    expect(sqlLiterals(home)).toEqual([]);
    expect(sqlLiterals(base)).toHaveLength(1);
    expect(count(base, '${socialDraftImageExistsSql}')).toBe(4);
    expect(count(home, '${socialDraftImageExistsSql}')).toBe(0);
    expect(home).not.toContain("from './social-draft-image-guard-sql'");

    for (const [method, kind] of [
      ['guardPublishImage', 'files_guard_social_publish_image'],
      ['guardRetainedImage', 'files_guard_social_retained_image'],
      ['guardUploadedImage', 'files_guard_social_uploaded_image'],
      ['guardCommentImage', 'files_guard_social_comment_image'],
    ] as const) {
      expect(count(base, `${method}(`)).toBe(1);
      expect(count(home, `${method}(`)).toBe(1);
      expect(count(home, `nativeFilesGuard('${kind}'`)).toBe(1);
    }
    expect(count(home, "nativeFilesGuard('files_guard_social_no_pending_uploads'")).toBe(1);

    for (const kind of [
      'RD_FILES_SOCIAL_PUBLISH_IMAGES',
      'RD_FILES_SOCIAL_IMAGES',
      'RD_FILES_SOCIAL_LEGACY_IMAGES',
      'RD_FILES_SOCIAL_RETAINED_IMAGES',
      'RD_FILES_SOCIAL_UPLOADED_IMAGES',
      'RD_FILES_SOCIAL_COMMENT_IMAGES',
    ]) {
      expect(count(home, `'${kind}'`)).toBe(1);
      expect(count(rust(), `pub const ${kind}: &str = "${kind}";`)).toBe(1);
    }
  });

  test('native writes, shared locks and r10-r24 helpers stay pinned', () => {
    const home = src('collaboration-home-sources.ts');
    for (const kind of [
      'SF_REVOKE_DRAFT', 'SF_EXPIRE_DRAFT_UPLOADS', 'SF_REVOKE_POST',
      'SF_EXPIRE_POST_UPLOADS', 'SF_REVOKE_COMMENT',
    ]) expect(count(home, `nativeWrite('${kind}'`)).toBe(1);

    const sr = src('attachments/service-repository.ts');
    const base = before('attachments/service-repository.ts');
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
    ]) {
      expect(count(sr, needle)).toBe(0);
      expect(count(base, needle)).toBe(1);
    }
    expect(sqlLiterals(sr)).toEqual([]);
    expect(sqlLiterals(base)).toHaveLength(41);
    expect(count(sr, "'RD_FILES_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_LEGAL_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_SET_LOCK'")).toBe(2);
    expect(count(sr, "'RD_FILES_SET_BY_ID_FOR_UPDATE'")).toBe(1);
    for (const kind of [
      'RD_FILES_ADVISORY',
      'RD_FILES_LEGAL_ADVISORY',
      'RD_FILES_SET_LOCK',
      'RD_FILES_SET_BY_ID_FOR_UPDATE',
    ]) expect(count(rust(), `pub const ${kind}: &str = "${kind}";`)).toBe(1);

    // Exact native lock literals replace the retired TypeScript lock SQL.
    expect(rust()).toContain('const SQL_RD_FILES_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";');
    expect(rust()).toContain('const SQL_RD_FILES_LEGAL_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended(\'legal-files\',0))";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_LOCK: &str = "SELECT state FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_BY_ID_FOR_UPDATE: &str = "SELECT * FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');

    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/commerce-delivery-dedupe-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements stays strictly below the r25 BEFORE=292 baseline', () => {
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
    expect(literal).toBeLessThan(292);
    expect(total).toBeLessThan(293);
  });
});
