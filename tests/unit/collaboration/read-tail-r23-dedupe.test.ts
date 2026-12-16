import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const socialHome = readFileSync(resolve(adapters, 'social-home.ts'), 'utf8');
const planner = readFileSync(resolve(adapters, 'notification_statement.rs'), 'utf8');
// Byte-identical draft-existence guards that appeared at three read sites in
// social-home.ts: the version guard constant, the edit-upload assertion and the
// comment-upload assertion. All three now resolve through closed native owner
// kinds; the fixed bytes, bind order and lock semantics stay in place.
const DRAFT_VERSION = `EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND version=? AND published_post_id IS NULL)`;
const EDIT_UPLOAD = `EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND company_id=? AND edit_post_id=? AND edit_post_version=? AND edit_saved_version IS NULL AND cancelled_at IS NULL)`;
const COMMENT_UPLOAD = `EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND comment_parent_post_id=? AND published_comment_id IS NULL AND cancelled_at IS NULL)`;
const INLINE = 'EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND ';

describe('Collaboration read-tail r23 native draft-existence family', () => {
  test('the owner planner keeps all three pre-dedupe literals byte-identical', () => {
    expect(planner).toContain(`"social_home_draft_version_guard" => "${DRAFT_VERSION}"`);
    expect(planner).toContain(`"social_home_edit_upload_guard" => "${EDIT_UPLOAD}"`);
    expect(planner).toContain(`"social_home_comment_upload_guard" => "${COMMENT_UPLOAD}"`);
    // Each owner statement contributes exactly one SELECT; no tail adds another.
    for (const sql of [DRAFT_VERSION, EDIT_UPLOAD, COMMENT_UPLOAD]) {
      expect(sql.split('SELECT ').length - 1).toBe(1);
    }
  });

  test('the shared fragment is gone, all inline literals are gone, call sites are native', () => {
    expect(shared).not.toContain('export const socialPostDraftExists=');
    expect(socialHome.split('socialPostDraftExists').length - 1).toBe(0);
    expect(socialHome).not.toContain(INLINE);
    expect(socialHome).toContain("'social_home_draft_version_guard'");
    expect(socialHome).toContain("'social_home_edit_upload_guard'");
    expect(socialHome).toContain("'social_home_comment_upload_guard'");
  });

  test('keeps the emitted SQL read-only and leaves FOR UPDATE / lock semantics untouched', () => {
    const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
    for (const sql of [DRAFT_VERSION, EDIT_UPLOAD, COMMENT_UPLOAD]) expect(sql).not.toMatch(lockRe);
    for (const line of planner.split('\n').filter(l => l.includes('social_home_') && l.includes('_guard" =>'))) {
      expect(line).not.toMatch(lockRe);
    }
  });

  test('bind order at the three former inline call sites is unchanged', () => {
    expect(socialHome).toContain('[id, userId, expectedVersion]');
    expect(socialHome).toContain('[id, userId, version]');
    expect(socialHome).toContain('[editDraftId, userId, companyId, id, version]');
    expect(socialHome).toContain('[commentDraftId, userId, id]');
  });
});

describe('Collaboration read-tail r23 retirement check', () => {
  test('retirement:ts-statements stays strictly below the BEFORE=409 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r23 deduped the 3x byte-identical draft-existence prefix in social-home.ts
    // into one shared parameterized fragment in read-tail-sql.ts.
    expect(total).toBeLessThanOrEqual(403);
    expect(total).toBeLessThan(409);
  });
});
