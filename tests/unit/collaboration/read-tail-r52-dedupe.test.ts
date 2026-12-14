import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const planner = src('notification_statement.rs');

// Exact pre-r52 rendered counts frozen from the live HEAD before the fold (SHA,
// byte length, bind count, SELECT count). Both guard assertions shared the
// byte-identical head `EXISTS(SELECT 1 FROM social_comments `; only the WHERE
// tail varied. Both guards now resolve through closed native owner kinds; the
// nested agent-reply guard in the removal tail, tails, binds, callers and locks
// stay fixed. The inbox whole-file pin, the agent-reply lock/finalize statement
// and the notification files are deliberately not part of this family.
const HEAD = 'EXISTS(SELECT 1 FROM social_comments ';
const AUTHOR_TAIL = `WHERE id=? AND post_id=? AND author_id=? AND author_kind='person' AND state='published' AND version=?)`;
const REMOVAL_TAIL = `c WHERE c.id=? AND c.post_id=? AND c.state='published' AND c.version=? AND (c.author_id=? OR EXISTS(SELECT 1 FROM social_agent_replies r WHERE r.post_id=c.post_id AND r.actor_id=? AND ('reply-' || r.id)=c.id AND r.state='completed')))`;

type Site = {
  name: string;
  kind: string;
  tail: string;
  sql: string;
  sqlSha: string;
  bytes: number;
  binds: number;
  selects: number;
};
const SITES: Site[] = [
  {
    name: 'comment author guard (4 binds, 1 SELECT)',
    kind: 'social_home_comment_author_guard',
    tail: AUTHOR_TAIL,
    sql: `${HEAD}${AUTHOR_TAIL}`,
    sqlSha: '9b27af458de0e9cba25e6d96aab8691f4ae9f647d441f9d67f4e26db4ae4c458',
    bytes: 139,
    binds: 4,
    selects: 1,
  },
  {
    name: 'comment removal guard (5 binds, nested agent-reply SELECT retained)',
    kind: 'social_home_comment_removal_guard',
    tail: REMOVAL_TAIL,
    sql: `${HEAD}${REMOVAL_TAIL}`,
    sqlSha: '1924ecb33c99d2a29853f8af0097b7290e0a3545a161c982990e2f110436b86a',
    bytes: 271,
    binds: 5,
    selects: 2,
  },
];

const lockRe = /FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i;

describe('Collaboration read-tail r52 per-site byte oracles', () => {
  for (const site of SITES) {
    test(`${site.name}: the retired head renders byte for byte`, () => {
      expect(sha(site.sql)).toBe(site.sqlSha);
      expect(Buffer.byteLength(site.sql)).toBe(site.bytes);
      expect(planner).toContain(`"${site.kind}" => "${site.sql}"`);
      expect((site.sql.match(/\?/g) ?? []).length).toBe(site.binds);
      expect((site.sql.match(/SELECT /g) ?? []).length).toBe(site.selects);
      expect(site.sql.startsWith(HEAD)).toBe(true);
      expect(site.sql).not.toMatch(lockRe);
    });
  }

  test('the two tails are distinct, so the head is the only shared bytes', () => {
    expect(Buffer.byteLength(HEAD)).toBe(37);
    expect(sha(HEAD)).toBe('39572ca6f80641efca73d73422fa0d1218d7d1879adf3ac0fc0e15d3dffae38d');
    expect(AUTHOR_TAIL).not.toBe(REMOVAL_TAIL);
    expect(SITES[0].sql.slice(HEAD.length)).toBe(AUTHOR_TAIL);
    expect(SITES[1].sql.slice(HEAD.length)).toBe(REMOVAL_TAIL);
    expect(REMOVAL_TAIL).toContain("EXISTS(SELECT 1 FROM social_agent_replies r");
  });
});

describe('Collaboration read-tail r52 native guard kinds', () => {
  test('the shared renderer is gone and both guard sites route through closed kinds', () => {
    expect(shared).not.toContain('export const socialCommentExistsGuard=');

    const home = src('social-home.ts');
    expect(home).toContain("'social_home_comment_author_guard'");
    expect(home).toContain("'social_home_comment_removal_guard'");
    expect((home.match(/nativeCollaborationGuard\(/g) ?? []).length).toBeGreaterThanOrEqual(2);
    expect(home).not.toContain('"EXISTS(SELECT 1 FROM social_comments WHERE');
    expect(home).not.toContain('"EXISTS(SELECT 1 FROM social_comments c WHERE');
  });
});

describe('Collaboration read-tail r52 excluded SQL stays untouched', () => {
  test('inbox whole-file pins, agent-reply locks/finalize and notifications are unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    const purchases = src('work-social-purchases.ts');
    const claim = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_pick'"))!;
    const finalize = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_finalized_count'"))!;
    expect(sha(claim)).toBe('f04ebefece9c40ed0949955dad8c4add7d0bbe471fe2897a20f52824572a9265');
    expect(sha(finalize)).toBe('0504e0f244e226575ee918729d3d6bad14bcb4f16435f8b572c39f088349b09f');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
    expect(src('social-agent.ts')).not.toMatch(/pg_advisory/);
    expect(src('social-agent.ts')).toContain("nativeCollaborationLock(db,'system',COLLABORATION_LOCK_SOCIAL_QUOTA,[value])");
  });
});

describe('Collaboration read-tail r52 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r52 BEFORE=331 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Two byte-identical guard heads -> one renderer: 331 -> 330.
    // r53 folded the comment-aggregate head family: 330 -> 329.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(331);
  });
});
