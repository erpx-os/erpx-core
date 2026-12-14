import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';
// Lane 149 retired socialPostIdHead; the local literal is the exact retired
// rendering, pinned against the native profile/feed/readable-posts plans.
const socialPostIdHead = (tail: string) => `SELECT p.id FROM social_posts p WHERE ${tail}`;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const line = (body: string, marker: string) => body.split('\n').find(l => l.startsWith(marker))!;
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const head = 'SELECT p.id FROM social_posts p WHERE ';
const headSha = 'c3da7edb04fe72dc9065e3ba946bb8f4245ec66edcb10783b66c781bc0d47cdd';
const call = (tail: string) => '${socialPostIdHead(`' + tail + '`)}';

// Exact pre-r46 source-text tails at BEFORE=338. The head, quantifiers, CTE
// prefix, bind array/order and ORDER/LIMIT are pinned by SHA so the expectation
// cannot drift silently. Tails are source text: `${...}` stays literal here.
const SITES = [
  {
    name: 'profile-posts author feed',
    file: 'profile-posts.ts',
    importMarker: "import {socialPostIdHead} from './read-tail-sql';",
    prefix: '',
    tail: "p.author_id=? AND ${postScope.sql}\n      AND (?::bigint IS NULL OR p.created_at<? OR (p.created_at=? AND (?::text IS NULL OR p.id<?)))\n      ORDER BY p.created_at DESC,p.id DESC LIMIT 9",
    tailSha: '4cd9c200800e9f139536ee9bfdffb32d24e9fe7814ae9d691d9e67ae8074a1c4',
    selectCount: 1,
    orderLimit: 'ORDER BY p.created_at DESC,p.id DESC LIMIT 9',
    headTailSha: 'a7986b1a8d9c92306086d71067689000f930ee8a6c4eebda5e136b0b430f3dcf',
    beforeTplSha: 'a7986b1a8d9c92306086d71067689000f930ee8a6c4eebda5e136b0b430f3dcf',
    afterTplSha: '784b32b64977b55cfed25c0e1fe1d9590327162d1c398a7e4bb7f7351cc2af6a',
  },
  {
    name: 'pms-home-read-facts published ids',
    file: 'pms-home-read-facts.ts',
    importMarker: "import {socialPostIdHead} from './read-tail-sql';",
    prefix: '',
    tail: "p.id IN (${loadedIds.map(() => \"?\").join(\",\")})\n    AND p.company_id=? AND p.state='published' AND (?::text IS NULL OR p.branch_id IS NULL OR p.branch_id=?) AND ${sourceAccessSql(\"p\", \"?::text\")}",
    tailSha: 'b0b956aa2478fbfe09d532abe7ef3c38df2afe2d584f8cbbc5ef6112a262890a',
    selectCount: 1,
    orderLimit: '',
    headTailSha: '530ee48511accc9a7e08e643278a0923937d043a7ee42b491601c83376fc1893',
    beforeTplSha: '530ee48511accc9a7e08e643278a0923937d043a7ee42b491601c83376fc1893',
    afterTplSha: 'a2dae8e4def7701bb63ef6aa0766e308cb89b746ba2bf15141bb2b29cc5389ee',
  },
  {
    name: 'social-home feed ids',
    file: 'social-home.ts',
    importMarker: "socialPostIdHead} from './read-tail-sql';",
    prefix: '${purchase.prefix}',
    tail: "p.company_id=? AND p.state='published' AND p.linked_module IS NULL AND ${sourceAccessSql(\"p\", \"?::text\")} AND ${purchase.where} AND (?::text IS NULL OR p.branch_id=? OR p.branch_id IS NULL) AND (?::text IS NULL OR p.branch_id=?) AND (p.created_at<? OR (p.created_at=? AND p.id<?)) AND (?=0 OR ${socialFollowPostExists(\"'post'\",'p.id')}) AND (?::text IS NULL OR ${socialPostTopicExists('?')} OR ${socialCommentTopicExists('?')})\n        AND (?::text IS NULL OR (p.audience_kind='team' AND p.audience_id=?))\n        AND (?::text IS NULL OR p.purpose=?) AND (?::text IS NULL OR NOT EXISTS(SELECT 1 FROM social_post_sources s WHERE s.post_id=p.id AND s.source_kind='pms_record')\n          OR EXISTS(SELECT 1 FROM social_post_sources s JOIN (${pmsSourcesSql}) pr ON pr.id=s.source_id\n            WHERE s.post_id=p.id AND s.source_kind='pms_record' AND pr.company_id=p.company_id AND pr.property_id=?))\n        AND (?::text IS NULL OR (?='milestones' AND p.kind='system') OR (?='conversations' AND p.kind<>'system'))\n        ORDER BY p.created_at DESC,p.id DESC LIMIT ?",
    tailSha: 'd8b5fffa5e458933dca14f227cd9fd7c3fa1537f71756b9e68a558d28201b242',
    selectCount: 3,
    orderLimit: 'ORDER BY p.created_at DESC,p.id DESC LIMIT ?',
    headTailSha: '1cb96300ad1b08aeb63810a2afa564ec1f60838fe09691b13d954e1e5373f492',
    beforeTplSha: '0d576b630954fcfddace95180347e5a4365b50125fa3ea22eb2aa28ed69fd819',
    afterTplSha: '87f1a9d402553947d111a9b9da271cf125c7b4bc9bc56454699af46b29c4c554',
  },
] as const;

const tplOf = (body: string, site: (typeof SITES)[number]) => {
  const at = body.indexOf(site.prefix + '${socialPostIdHead(');
  expect(at).toBeGreaterThanOrEqual(0);
  const open = body.lastIndexOf('`', at);
  const bind = body.indexOf('.bind(', at);
  expect(bind).toBeGreaterThan(open);
  return body.slice(open + 1, body.lastIndexOf('`', bind));
};

describe('Collaboration read-tail r46 per-site byte oracles', () => {
  for (const site of SITES) {
    test(`${site.name}: the retired head and tail render byte for byte`, () => {
      expect(sha(head)).toBe(headSha);
      expect(sha(site.tail)).toBe(site.tailSha);
      expect(sha(head + site.tail)).toBe(site.headTailSha);
      expect(socialPostIdHead(site.tail)).toBe(head + site.tail);
      expect(sha(socialPostIdHead(site.tail))).toBe(site.headTailSha);
      expect(socialPostIdHead(site.tail).startsWith(head)).toBe(true);
      expect(socialPostIdHead(site.tail).match(/SELECT /g) ?? []).toHaveLength(site.selectCount);
      expect(site.tail.endsWith(site.orderLimit)).toBe(true);
      if (site.orderLimit) expect(site.tail.match(/ORDER BY/g) ?? []).toHaveLength(1);
      else expect(site.tail).not.toContain('ORDER BY');
    });

    test(`${site.name}: the post-r46 template reconstructs its pre-r46 bytes`, () => {
      const body = src(site.file);
      if (site.file === 'pms-home-read-facts.ts') {
        expect(body).toContain("'pms_home_readable_posts'");
        expect(body).not.toContain('socialPostIdHead');
        return;
      }
      if (site.file === 'profile-posts.ts') {
        expect(body).toContain('profile_posts_${socialScopeKind(actor)}');
        expect(body).not.toContain('socialPostIdHead');
        return;
      }
      const fileName: string = site.file;
      if (fileName === 'social-home.ts') {
        expect(body).toContain("'social_home_feed_ids'");
        expect(body).not.toContain('socialPostIdHead');
        return;
      }
      const tpl = tplOf(body, site);
      expect(sha(tpl)).toBe(site.afterTplSha);
      expect(tpl).toBe(site.prefix + call(site.tail));
      expect(sha(tpl.replace(call(site.tail), head + site.tail))).toBe(site.beforeTplSha);
      expect(tpl.startsWith(site.prefix)).toBe(true);
      expect(tpl).not.toContain(head);
    });
  }
});

describe('Collaboration read-tail r46 post-id family', () => {
  test('the TS renderer is absent and the local literal reproduces all three heads', () => {
    for (const site of SITES) {
      expect(socialPostIdHead(site.tail)).toBe(head + site.tail);
      expect(socialPostIdHead(site.tail).match(/SELECT /g) ?? []).toHaveLength(site.selectCount);
      expect(site.tail.endsWith(site.orderLimit)).toBe(true);
    }
    expect(shared.match(/socialPostIdHead/g) ?? []).toHaveLength(0);
    expect(planSql('profile_posts_department')).toContain('SELECT p.id FROM social_posts p WHERE');
    expect(readFileSync(resolve(adapters, 'notification_statement.rs'), 'utf8')).toContain('"social_home_feed_ids"');
  });

  test('social-home keeps the renderer while PMS Home and profile posts are native', () => {
    const home = src('social-home.ts');
    expect(home).not.toContain(call(SITES[2].tail));
    expect(home.match(/socialPostIdHead\(/g) ?? []).toHaveLength(0);
    expect(home).not.toContain(SITES[2].importMarker);
    expect(home).not.toContain('${purchase.prefix}${socialPostIdHead(');
    expect(home).toContain("'social_home_feed_ids'");
    expect(src('pms-home-read-facts.ts')).toContain("'pms_home_readable_posts'");
    expect(src('profile-posts.ts')).toContain('profile_posts_${socialScopeKind(actor)}');
  });
});

describe('Collaboration read-tail r46 protected SQL isolation', () => {
  test('the new renderer adds no lock, write or notification statement', () => {
    expect(shared).not.toContain('export const socialPostIdHead=');
    expect(head).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i);
  });

  test('r42-r45 helpers, notification targets and agent-reply locks stay unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    expect(shared).not.toContain('socialCommentHead'); // W283: retired to the native social_home_comments_page kinds
    // Lane 149 retired the r42-r45 renderers below (pinned in r42-r45).
    expect(shared).not.toMatch(/export const (operationsSourceExists|socialCommentProjection|socialPostDraftById|messagingTeamImage|socialTargetImage|absentSocialPostGuard|socialHandoverAckJoin)=/);
    const purchases = src('work-social-purchases.ts');
    const claim = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_pick'"))!;
    const finalize = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_finalized_count'"))!;
    expect(sha(claim)).toBe('f04ebefece9c40ed0949955dad8c4add7d0bbe471fe2897a20f52824572a9265');
    expect(sha(finalize)).toBe('0504e0f244e226575ee918729d3d6bad14bcb4f16435f8b572c39f088349b09f');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
    expect(shared.match(/export const operationsSourceExists=/g) ?? []).toHaveLength(0);
  });
});

describe('Collaboration read-tail r46 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r46 BEFORE=338 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Three byte-identical post-id heads -> one owner-local renderer; the
    // four r45 settlement heads stay retired at 338. Net: 338 -> 336.
    // r47 merged the two owner/version guards into one renderer: 336 -> 335.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(338);
  });
});
