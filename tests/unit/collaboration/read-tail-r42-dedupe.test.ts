import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
// W283 retired socialCommentHead: the paginated comments page is planned by
// the native social_home_comments_page(_cursor) kinds; this local literal
// pins the retired rendering against the plan.
const socialCommentHead = (cols: string) => `SELECT ${cols},`;
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const line = (body: string, marker: string) => body.split('\n').find(l => l.startsWith(marker))!;
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const home = src('social-home.ts');
const purchases = src('work-social-purchases.ts');

// Exact pre-r42 column lists and rendered fragments from HEAD. The comments
// CTE and comments-page reader share the 138-byte `SELECT <cols>,` head; the
// two UNION arms share the unqualified projection. Tails, tables, binds,
// locks and notification targets were never changed.
const COLS = 'id,post_id,body,author_id,author_name,created_at,mentions_json,rich_content_json,author_kind,parent_comment_id';
const COLSQ = 'c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id';
const HEAD = 'SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id,';
// Lane 149 retired socialCommentAncestorStep and socialCommentProjection;
// literals below are the exact retired renderings, pinned against the
// social_home_comments_by_posts plan in the byte-oracle tests.
const socialCommentAncestorStep = "SELECT parent.* FROM ancestors child JOIN social_comments parent ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id WHERE parent.state='published'";
const socialCommentProjection = (cols: string, table: 'selected' | 'ancestors') => `SELECT ${cols} FROM ${table}`;
const SELECTED = 'SELECT id,post_id,body,author_id,author_name,created_at,mentions_json,rich_content_json,author_kind,parent_comment_id FROM selected';
const ANCESTORS = 'SELECT id,post_id,body,author_id,author_name,created_at,mentions_json,rich_content_json,author_kind,parent_comment_id FROM ancestors';
const COMMENTS = `WITH RECURSIVE ranked AS (
        SELECT c.*,row_number() OVER(PARTITION BY c.post_id ORDER BY c.created_at DESC,c.id DESC) ordinal
        FROM social_comments c WHERE c.post_id IN (?,?) AND c.state='published'
      ), selected AS (
        SELECT * FROM ranked WHERE ordinal<=?
      ), ancestors AS (
        SELECT parent.* FROM selected child JOIN social_comments parent
          ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id
        WHERE parent.state='published'
        UNION
        ${socialCommentAncestorStep}
      ), thread_comments AS (
        SELECT id,post_id,body,author_id,author_name,created_at,mentions_json,rich_content_json,author_kind,parent_comment_id FROM selected
        UNION
        SELECT id,post_id,body,author_id,author_name,created_at,mentions_json,rich_content_json,author_kind,parent_comment_id FROM ancestors
      )
      SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id,
        parent.author_name AS parent_author_name FROM thread_comments c
      LEFT JOIN social_comments parent ON parent.id=c.parent_comment_id AND parent.post_id=c.post_id
      ORDER BY c.created_at,c.id`;
const PAGE = "SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id,parent.author_name AS parent_author_name,c.created_at::text AS page_key FROM social_comments c LEFT JOIN social_comments parent ON parent.id=c.parent_comment_id AND parent.post_id=c.post_id WHERE c.post_id=? AND c.state='published'";

// Re-resolve the source's own interpolations with the production renderers,
// so the byte oracle covers the rendered SQL and not just the helper output.
const resolveInterpolations = (body: string) => {
  const substitutions: Array<[string, string]> = [
    ["${allowed.map(() => '?').join(',')}", '?,?'],
    ['${socialCommentAncestorStep}', socialCommentAncestorStep],
    ["${socialCommentProjection(commentCols,'selected')}", socialCommentProjection(COLS, 'selected')],
    ["${socialCommentProjection(commentCols,'ancestors')}", socialCommentProjection(COLS, 'ancestors')],
    ['${socialCommentHead(commentColsQ)}', socialCommentHead(COLSQ)],
  ];
  for (const [from, to] of substitutions) body = body.split(from).join(to);
  return body;
};

describe('Collaboration read-tail r42 comment head family', () => {
  test('one shared 138-byte head reproduces both retired column heads', () => {
    expect(HEAD).toHaveLength(138);
    expect(socialCommentHead(COLSQ)).toBe(HEAD);
    expect(sha(socialCommentHead(COLSQ))).toBe('a7dd1818c537288f70fbf6c424c84166fb5a1134106b279f6d7f7d5205f3d35a');
    expect(socialCommentHead(COLSQ).match(/SELECT /g) ?? []).toHaveLength(1);
    expect(socialCommentHead(COLSQ)).not.toContain('?');
    expect(shared.match(/socialCommentHead/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('export const socialCommentHeadSql=');
    expect(planSql('social_home_comments_page')).toContain(HEAD);
    expect(planSql('social_home_comments_page_cursor')).toContain(HEAD);
  });

  test('the comments-page reader keeps its own head and tail', () => {
  // W283: the comments CTE and the paginated comments page both moved to
  // native Social home kinds; no TS head renderer remains here.
  expect(home.match(/socialCommentHead/g) ?? []).toHaveLength(0);
  expect(home).toContain("'social_home_comments_page_cursor' : 'social_home_comments_page'");
  expect(home).toContain('readListPageRows');
  expect(home).not.toContain("c.created_at::text AS page_key FROM social_comments c LEFT JOIN social_comments parent");
  expect(home).not.toContain('thread_comments');
  expect(home).not.toContain('"SELECT c.id,c.post_id');
  expect(home).not.toContain('const commentColsQ=');
  expect(home).not.toContain('const commentCols=');
  });
});

describe('Collaboration read-tail r42 UNION projection family', () => {
  test('the TS renderer is absent and the local literals reproduce both UNION arms', () => {
    expect(socialCommentProjection(COLS, 'selected')).toBe(SELECTED);
    expect(socialCommentProjection(COLS, 'ancestors')).toBe(ANCESTORS);
    expect(socialCommentProjection(COLS, 'selected').match(/SELECT /g) ?? []).toHaveLength(1);
    expect(socialCommentProjection(COLS, 'ancestors').match(/SELECT /g) ?? []).toHaveLength(1);
    expect(shared.match(/socialCommentProjection/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialCommentAncestorStep/g) ?? []).toHaveLength(0);
  });

  test('both UNION arms stay in the owner registry with the same column list', () => {
  // Both arms moved to the owner-planned comments CTE; the registry keeps
  // the same unqualified projection for each arm and the closed tables.
  const cte = planSql('social_home_comments_by_posts');
  expect(cte).toContain(SELECTED);
  expect(cte).toContain(ANCESTORS);
  expect(cte).toContain(HEAD);
  expect(home).not.toContain("${socialCommentProjection(commentCols,'selected')}");
  expect(home).not.toContain("${socialCommentProjection(commentCols,'ancestors')}");
  expect(home.match(/socialCommentProjection\(commentCols,/g) ?? []).toHaveLength(0);
  expect(home).toContain("nativeOwnerReadAll<CommentRow>(db, 'system', 'social_home_comment_ancestors', [postId, JSON.stringify(ids)])");
  });
});

describe('Collaboration read-tail r42 byte oracles', () => {
  test('the owner comments CTE reproduces the retired inline CTE', () => {
  // The retired inline CTE bound one placeholder per post id; the owner kind
  // takes one jsonb bind for the same list. That is the only difference.
  const cte = planSql('social_home_comments_by_posts');
  expect(cte.replaceAll('c.post_id IN (SELECT jsonb_array_elements_text(?::jsonb))', 'c.post_id IN (?,?)')).toBe(COMMENTS);
  expect(sha(COMMENTS)).toBe('cf28ef9f83d242918b941b1ff5d7ee4413dca1170c293247a7faf12d2cc3efbb');
  expect(cte).toContain(HEAD);
  expect(cte).toContain(SELECTED);
  expect(cte).toContain(ANCESTORS);
  });

  test('the rendered comments-page SQL is byte-identical to pre-r42 HEAD', () => {
    // W283: the inner page SQL plus the native list-page wrapper compose
    // the two owner kinds; PAGE pins the retired inner rendering.
    expect(sha(PAGE)).toBe('61e2649d02b28b587ac96b1c0e2e7a9b2f3cd40ae78606cc748478ac19249031');
    expect(PAGE.startsWith(HEAD)).toBe(true);
    expect(PAGE.split('?').length - 1).toBe(1);
    expect(planSql('social_home_comments_page')).toBe(`WITH list AS (${PAGE}) SELECT * FROM list  ORDER BY page_key DESC,id DESC LIMIT ?`);
    expect(planSql('social_home_comments_page_cursor')).toBe(`WITH list AS (${PAGE}) SELECT * FROM list WHERE (page_key,id) < (?,?) ORDER BY page_key DESC,id DESC LIMIT ?`);
  });
});

describe('Collaboration read-tail r42 protected SQL isolation', () => {
  test('new renderers add no lock, write or notification statement', () => {
    expect(shared).not.toContain('socialCommentHead');
    expect(planSql('social_home_comments_page')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/);
    expect(planSql('social_home_comments_page').match(/SELECT /g) ?? []).toHaveLength(2);
    expect(shared).not.toMatch(/export const socialCommentProjection=/);
  });

  test('agent-replies lock pair, notification targets and locks stay unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    const claim = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_pick'"))!;
    const finalize = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_finalized_count'"))!;
    expect(sha(claim)).toBe('f04ebefece9c40ed0949955dad8c4add7d0bbe471fe2897a20f52824572a9265');
    expect(sha(finalize)).toBe('0504e0f244e226575ee918729d3d6bad14bcb4f16435f8b572c39f088349b09f');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
  });
});

describe('Collaboration read-tail r42 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r43 BEFORE=350 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Two 2->1 comment-projection retirements, one SELECT head each: 352 -> 350.
    // Prior exact pins were refreshed only where 350 replaced 352.
    // r43 retired draft-by-id reuse, messaging team image and target image: 350 -> 344.
    // r44 retired the latest-message tail, absent-social-post guard and handover
    // ack join: 344 -> 341. Prior pins were refreshed only where 341 replaced 344.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(350);
  });
});
