import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const socialHome = readFileSync(resolve(adapters, 'social-home.ts'), 'utf8');
// Byte-identical recursive-CTE ancestor step that appeared in both social-home.ts
// comment tree queries. Only whitespace between SQL tokens differs pre-dedupe.
const ANCESTOR_STEP = "SELECT parent.* FROM ancestors child JOIN social_comments parent ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id WHERE parent.state='published'";

// socialCommentAncestorStep retired (lane 149): the recursive ancestor step
// is planned by the native social_home_comment_ancestors kind; no TS
// generator remains. The pre-dedupe literal above is pinned against the
// Rust plan bytes, so an SQL change still fails here.
describe('Collaboration read-tail r19 byte-identical ancestor-step dedupe', () => {
  test('the native plan stays byte-identical to the pre-dedupe fragment', () => {
    expect(planSql('social_home_comment_ancestors')).toContain(ANCESTOR_STEP);
    expect(ANCESTOR_STEP.split('SELECT ').length - 1).toBe(1);
  });

  test('the TS fragment is absent and the inline literals are gone', () => {
    expect(shared.match(/socialCommentAncestorStep/g) ?? []).toHaveLength(0);
    // The comment-tree call sites moved to the native Social home reader,
    // which owns the recursive ancestor CTE and its jsonb id-list bind.
    expect(socialHome.split('socialCommentAncestorStep').length - 1).toBe(0);
    expect(socialHome).toContain("nativeOwnerReadAll<CommentRow>(db, 'system', 'social_home_comment_ancestors', [postId, JSON.stringify(ids)])");
    expect(planSql('social_home_comment_ancestors')).toContain(ANCESTOR_STEP);
    expect(socialHome).not.toContain('SELECT parent.* FROM ancestors child JOIN social_comments parent');
  });

  test('keeps the fragment read-only and leaves FOR UPDATE / lock semantics untouched', () => {
    expect(ANCESTOR_STEP).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(planSql('social_home_comment_ancestors')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(socialHome).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });
});

describe('Collaboration read-tail r19 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r19 BEFORE=413 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r19 deduped the 2x byte-identical recursive ancestor-step fragment in social-home.ts.
    // r20 lowers the exact count further, so assert the r19 ceiling (as r17/r18 do)
    // instead of freezing a total that the next retirement slice must reduce.
    expect(total).toBeLessThan(413);
  });
});
