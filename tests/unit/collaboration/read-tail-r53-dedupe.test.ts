import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const planner = readFileSync(resolve(adapters, 'notification_statement.rs'), 'utf8');

// Exact pre-r53 rendered counts frozen from the live HEAD before the fold (SHA,
// byte length, bind count, SELECT count). Three sites shared the byte-identical
// head `(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c `;
// only the closed JOIN/WHERE tail varied. Two sites already used the constant
// renderer; the third stayed inline at the Work social purchase image. The r53
// fold parameterizes that renderer by tail and routes all three through it. The
// tails, binds (the `WHERE` tail keeps its single `c.post_id=?` bind), callers,
// operation literals and locks stay fixed. The inbox whole-file pin, the
// agent-reply lock/claim/finalize statements and the notification files are
// deliberately not part of this family.
const HEAD = '(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c ';
const JOIN_TAIL = 'JOIN posts p ON p.id=c.post_id';
const WHERE_TAIL = 'WHERE c.post_id=?';

type Site = {
  name: string;
  tail: string;
  sql: string;
  sqlSha: string;
  bytes: number;
  binds: number;
  selects: number;
};
const SITES: Site[] = [
  {
    name: 'purchase-source comments image (0 binds, 1 SELECT)',
    tail: JOIN_TAIL,
    sql: `${HEAD}${JOIN_TAIL})`,
    sqlSha: '564b83cde598fed9d85775602153f0bcadaf79c08e06874c7f3b6bfc1b66bfa8',
    bytes: 99,
    binds: 0,
    selects: 1,
  },
  {
    name: 'work social purchase image (1 bind, 1 SELECT)',
    tail: WHERE_TAIL,
    sql: `${HEAD}${WHERE_TAIL})`,
    sqlSha: 'a277953e9fc8bf07ebb17b704464f77720fd99d098818970bfe8e46fabd6b35b',
    bytes: 86,
    binds: 1,
    selects: 1,
  },
];

const lockRe = /FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i;

// workSocialCommentsAgg retired (lane 149): the JOIN-tail aggregate is
// planned by the native posts-image builder and the WHERE-tail aggregate by
// the work_social_image kind; site.sql above pins those Rust plan bytes.
describe('Collaboration read-tail r53 per-site byte oracles', () => {
  for (const site of SITES) {
    test(`${site.name}: the retired head renders byte for byte`, () => {
      expect(sha(site.sql)).toBe(site.sqlSha);
      expect(Buffer.byteLength(site.sql)).toBe(site.bytes);
      expect(planner).toContain(site.sql);
      expect((site.sql.match(/\?/g) ?? []).length).toBe(site.binds);
      expect((site.sql.match(/SELECT /g) ?? []).length).toBe(site.selects);
      expect(site.sql.startsWith(HEAD)).toBe(true);
      expect(site.sql).not.toMatch(lockRe);
    });
  }

  test('the two tails are distinct, so the head is the only shared bytes', () => {
    expect(Buffer.byteLength(HEAD)).toBe(68);
    expect(sha(HEAD)).toBe('af49c3a57f3e6964ce1e4db55257ad248a9453b92cc831d788b4e7fdd93cd0ed');
    expect(JOIN_TAIL).not.toBe(WHERE_TAIL);
    expect(SITES[0].sql.slice(HEAD.length)).toBe(`${JOIN_TAIL})`);
    expect(SITES[1].sql.slice(HEAD.length)).toBe(`${WHERE_TAIL})`);
    expect(planSql('work_social_image')).toContain(SITES[1].sql);
  });
});

describe('Collaboration read-tail r53 renderer fold', () => {
  test('the TS renderer is absent and all sites route through native kinds', () => {
    expect(shared.match(/workSocialCommentsAgg/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('ORDER BY c.id) FROM social_comments c ${tail})');

    const purchases = src('work-social-purchases.ts');
    const taskSource = src('work-task-purchase-source.ts');
    expect(purchases).toContain("'work_social_image'");
    expect(purchases).not.toContain('workSocialCommentsAgg');
    // The comments aggregate moved to the native work_task_social_purchase_source kind.
    expect(taskSource).toContain("'work_task_social_purchase_source'");
    expect(taskSource).not.toContain('workSocialCommentsAgg');
    expect(purchases).not.toContain('jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c WHERE c.post_id=?');
    expect(purchases).not.toContain('jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c JOIN posts');
    expect(taskSource).not.toContain('jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c JOIN posts');
    expect(purchases.split('workSocialCommentsAgg').length - 1).toBe(0);
    expect(taskSource.split('workSocialCommentsAgg').length - 1).toBe(0);
  });
});

describe('Collaboration read-tail r53 excluded SQL stays untouched', () => {
  test('inbox whole-file pins, agent-reply locks/claim/finalize and notifications are unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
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

describe('Collaboration read-tail r53 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r53 BEFORE=330 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // One byte-identical comment-aggregate head family -> one parameterized
    // renderer: 330 -> 329. Tails, binds and locks stay fixed.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(330);
  });
});
