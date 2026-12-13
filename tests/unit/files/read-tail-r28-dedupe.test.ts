import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { historicalSource, sqlLiterals } from './historical-source';
const PRIVATE_IMAGE_COLUMNS_SQL = 'SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes';

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
// Fixed pre-migration baseline: the three private-image reads still composed
// the shared TypeScript prefix; it remains the historical record now.
const BASE = '158371c264ed51e218a7591541881da759b25117';
const before = (name: string) => historicalSource(BASE, `modules/files/server/src/adapters/${name}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const rust = () => readFileSync(resolve(srcRoot, 'domain', 'files_wave1b.rs'), 'utf8');

const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;
const PREFIX = 'SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes';
const NEEDLE = '${PRIVATE_IMAGE_COLUMNS_SQL}';

/** Render the template literal at `occurrence` by expanding only the shared
 * prefix; all other interpolations stay as source text, as in r21/r27. */
function rendered(text: string, occurrence = 0): string {
  let i = -1;
  for (let n = 0; n <= occurrence; n++) i = text.indexOf(NEEDLE, i + 1);
  const start = i + NEEDLE.length;
  return PREFIX + text.slice(start, text.indexOf('`', start));
}

describe('Files read-tail r28 byte-identical private-image projection family', () => {
  test('shared prefix is the exact byte-identical read-only literal', () => {
    expect(PRIVATE_IMAGE_COLUMNS_SQL).toBe(PREFIX);
    expect(Buffer.byteLength(PRIVATE_IMAGE_COLUMNS_SQL, 'utf8')).toBe(58);
    expect(PRIVATE_IMAGE_COLUMNS_SQL).not.toMatch(
      /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|\bcount\s*\(/i,
    );
  });

  test('the three retired private-image reads use exact native kinds', () => {
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r28-source-sql.ts'))).toBe(false);
    expect(count(before('read-tail-r28-source-sql.ts'), 'PRIVATE_IMAGE_COLUMNS_SQL =')).toBe(1);
    const sites = [
      ['collaboration-agent-sources.ts', 'RD_FILES_AGENT_IMAGE_SOURCE', 0],
      ['social-agent-image-sources.ts', 'RD_FILES_SOCIAL_AGENT_IMAGE', 1],
      ['legal-portal-repository.ts', 'RD_FILES_LEGAL_PORTAL_STAGED', 1],
    ] as const;
    for (const [file, kind, baseLiterals] of sites) {
      const current = src(file);
      const base = before(file);
      expect(count(base, '${PRIVATE_IMAGE_COLUMNS_SQL}')).toBe(1);
      expect(count(current, '${PRIVATE_IMAGE_COLUMNS_SQL}')).toBe(0);
      expect(count(current, `'${kind}'`)).toBe(1);
      expect(count(rust(), `pub const ${kind}: &str = "${kind}";`)).toBe(1);
      expect(sqlLiterals(current)).toEqual([]);
      expect(sqlLiterals(base)).toHaveLength(baseLiterals);
      expect(current).not.toContain(PREFIX);
    }
  });

  test('all three rendered statements are byte-identical to their pre-dedupe literals', () => {
    expect(rendered(before('collaboration-agent-sources.ts'))).toBe(
      `SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes FROM attachments a \${socialDraftAttachmentJoin}
          WHERE a.id=? AND d.company_id=? AND a.owner_type='social_draft'
            AND (d.published_post_id=? OR (d.edit_post_id=? AND d.edit_saved_version IS NOT NULL) OR (d.comment_parent_post_id=? AND d.published_comment_id=?))
            AND a.revoked_at IS NULL AND a.media_type IN ('image/jpeg','image/png','image/webp')`,
    );
    expect(rendered(before('social-agent-image-sources.ts'))).toBe(
      `SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes,
 jsonb_build_object('attachment',to_jsonb(a),'draft',to_jsonb(d),'intent',to_jsonb(u),
 \${SCANS_WITNESS_SQL}
 FROM attachments a \${socialDraftAttachmentJoin} LEFT JOIN upload_intents u ON u.id=a.upload_id AND u.company_id=a.company_id
 WHERE a.id=? AND d.company_id=? AND a.owner_type='social_draft'
 AND (d.published_post_id=? OR d.edit_post_id=? AND d.edit_saved_version IS NOT NULL OR d.comment_parent_post_id=? AND d.published_comment_id=?)
 AND a.revoked_at IS NULL AND a.media_type IN ('image/jpeg','image/png','image/webp')`,
    );
    expect(rendered(before('legal-portal-repository.ts'))).toBe(
      `SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes,s.expected_target_version,
 CASE WHEN s.state='draft' AND l.state='draft' AND i.status='ready' AND a.source_state='available' AND a.revoked_at IS NULL THEN 1 ELSE 0 END recovery_draft,
 jsonb_build_object('source',to_jsonb(a),'upload',to_jsonb(i),'link',to_jsonb(l),'set',to_jsonb(s))::text image,
 CASE WHEN a.owner_type='legal_item' AND a.owner_id=? AND a.purpose='legal_portal_submission' AND a.created_by=? AND a.object_key=? AND a.original_name=?
  AND i.id=? AND i.company_id=a.company_id AND i.owner_type=a.owner_type AND i.owner_id=a.owner_id AND i.purpose=a.purpose
  AND i.created_by=a.created_by AND i.owner_version=s.expected_target_version AND i.final_key=a.object_key AND i.original_name=a.original_name
  AND i.attachment_set_id=s.id AND i.attachment_link_id=l.id
  AND l.id=? AND l.created_by=a.created_by AND l.attachment_id=a.id
  AND s.id=? AND s.company_id=a.company_id AND s.target_type=a.owner_type AND s.target_id=a.owner_id
  AND s.component_kind='action' AND s.component_ref=? AND s.purpose_key=a.purpose AND s.created_by=a.created_by
  AND s.audience_json::jsonb->>'portalShareId'=? THEN 1 ELSE 0 END scope_matches
 FROM attachments a LEFT JOIN upload_intents i ON i.id=a.upload_id
 LEFT JOIN attachment_links l ON l.id=i.attachment_link_id LEFT JOIN attachment_sets s ON s.id=l.set_id
 WHERE a.id=? AND a.company_id=?`,
    );
  });

  test('native locks and r10-r27 helpers stay pinned', () => {
    expect(src('social-agent-image-sources.ts'))
      .toContain('nativeFilesLock(FILES_LOCK_SOCIAL_AGENT_IMAGE_SOURCES,database)');
    expect(count(src('files-lock-plans.json'), '"files_lock_social_agent_image_sources": "LOCK TABLE attachments,upload_intents,attachment_scan_attempts IN SHARE ROW EXCLUSIVE MODE"')).toBe(1);
    expect(count(src('collaboration-home-sources.ts'), '${SELECT_ATTACHMENT_ID_SQL}')).toBe(0);

    const sr = src('attachments/service-repository.ts');
    const base = before('attachments/service-repository.ts');
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
      'SELECT count(DISTINCT candidate.id)',
      'SELECT COALESCE(max(revision),0)+1 AS next_revision',
    ]) {
      expect(count(sr, needle)).toBe(0);
      expect(count(base, needle)).toBe(1);
    }
    expect(sqlLiterals(sr)).toEqual([]);
    expect(sqlLiterals(base)).toHaveLength(61);
    expect(count(sr, "'RD_FILES_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_LEGAL_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_SET_LOCK'")).toBe(2);
    expect(count(sr, "'RD_FILES_SET_BY_ID_FOR_UPDATE'")).toBe(1);
    expect(count(sr, "'RD_FILES_DRAFT_SET_COUNT'")).toBe(1);
    expect(count(sr, "'RD_FILES_PUBLICATION_NEXT_REVISION'")).toBe(1);
    for (const kind of [
      'RD_FILES_ADVISORY',
      'RD_FILES_LEGAL_ADVISORY',
      'RD_FILES_SET_LOCK',
      'RD_FILES_SET_BY_ID_FOR_UPDATE',
      'RD_FILES_DRAFT_SET_COUNT',
      'RD_FILES_PUBLICATION_NEXT_REVISION',
    ]) expect(count(rust(), `pub const ${kind}: &str = "${kind}";`)).toBe(1);

    // Exact native lock literals replace the retired TypeScript lock SQL.
    expect(rust()).toContain('const SQL_RD_FILES_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";');
    expect(rust()).toContain('const SQL_RD_FILES_LEGAL_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended(\'legal-files\',0))";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_LOCK: &str = "SELECT state FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_BY_ID_FOR_UPDATE: &str = "SELECT * FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');
    expect(count(rust(), 'SELECT count(DISTINCT candidate.id)')).toBe(1);

    expect(existsSync(resolve(adapterDir, 'read-tail-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/commerce-delivery-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/social-draft-image-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(adapterDir, 'read-tail-r26-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(adapterDir, 'read-tail-r27-source-sql.ts'))).toBe(false);
    expect(src('collaboration-agent-sources.ts')).not.toContain('${SELECT_ATTACHMENT_ID_SQL}');
  });

  test('retirement:ts-statements is strictly below the r28 BEFORE=279 baseline', () => {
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
    expect(literal).toBeLessThan(279);
    expect(total).toBeLessThan(279);
  });
});
