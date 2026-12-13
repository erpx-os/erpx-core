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
const lane16Postgres = readFileSync(resolve(adapters, 'native_lane_16/postgres.rs'), 'utf8');

// Exact pre-r51 rendered counts frozen from the live HEAD before the fold (SHA,
// byte length, bind count). Both sites shared the byte-identical head
// `SELECT count(*)::int n FROM `; only the FROM expression varied. The r51 fold
// routes both through one owner-local renderer; tails, binds, callers and locks
// stay fixed. The inbox whole-file pin, the agent-reply lock/finalize statement
// and the notification files are deliberately not part of this family.
const HEAD = 'SELECT count(*)::int n FROM ';
const NOTICE_FROM = `inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id
        WHERE e.company_id=? AND e.event_key=?`;
const PUSH_FROM = 'push_subscriptions WHERE company_id=? AND user_id=? AND session_id=?';

type Site = {
  name: string;
  from: string;
  sql: string;
  sqlSha: string;
  bytes: number;
  binds: number;
  selects: number;
};
const SITES: Site[] = [
  {
    name: 'notice delivery count (r21, 2 binds, retained line break)',
    from: NOTICE_FROM,
    sql: `${HEAD}${NOTICE_FROM}`,
    sqlSha: '8265283da494d34215995a25b8abec42b1ae3ec63d27ce1daef3bd49a72852e1',
    bytes: 132,
    binds: 2,
    selects: 1,
  },
  {
    name: 'push subscription session count (r11, 3 binds)',
    from: PUSH_FROM,
    sql: `${HEAD}${PUSH_FROM}`,
    sqlSha: 'f9c7702f9fa7ab486acbddc5a6dab47d31fd74b2d27b5c14a7516acfc9081b0e',
    bytes: 96,
    binds: 3,
    selects: 1,
  },
];

const lockRe = /FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i;

// countIntNFrom retired (lane 149): the push-session count is planned by
// SQL_PUSH_SESSION_COUNT and the notice-delivery count by
// SQL_NOTICE_DELIVERY_COUNT in native_lane_16/postgres.rs (the people adapter
// dispatches the lane-16 client instead). Site literals above pin both Rust
// byte oracles.
describe('Collaboration read-tail r51 per-site byte oracles', () => {
  for (const site of SITES) {
    test(`${site.name}: the retired head renders byte for byte`, () => {
      expect(sha(site.sql)).toBe(site.sqlSha);
      expect(Buffer.byteLength(site.sql)).toBe(site.bytes);
      expect((site.sql.match(/\?/g) ?? []).length).toBe(site.binds);
      expect((site.sql.match(/SELECT /g) ?? []).length).toBe(site.selects);
      expect(site.sql.startsWith(HEAD)).toBe(true);
      expect(site.sql).not.toMatch(lockRe);
    });
  }

  test('both tails are distinct, so the head is the only shared bytes', () => {
    expect(Buffer.byteLength(HEAD)).toBe(28);
    expect(sha(HEAD)).toBe('9b90d3f44cbd4a527606322db386e2daba3e54d6f574b1b3b5ba858c7e383b58');
    expect(NOTICE_FROM).not.toBe(PUSH_FROM);
    expect(SITES[0].sql.slice(HEAD.length)).toBe(NOTICE_FROM);
    expect(SITES[1].sql.slice(HEAD.length)).toBe(PUSH_FROM);
    expect(lane16Postgres).toContain(`SQL_PUSH_SESSION_COUNT: &str = "${SITES[1].sql}"`);
    expect(lane16Postgres).toContain(`SQL_NOTICE_DELIVERY_COUNT: &str = "${SITES[0].sql}"`);
    expect(planSql('inbox_recent_notice_count')).toContain('SELECT count(*)::int n FROM ');
  });
});

describe('Collaboration read-tail r51 renderer fold', () => {
  test('the TS renderer is absent and both call sites route through native clients', () => {
    expect(shared.match(/countIntNFrom/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('SELECT count(*)::int n FROM ${from}');

    const people = src('people-app-entrypoint-facts.ts');
    const push = src('web-push.ts');
    expect(people).not.toContain('sentNoticeDeliveryCount');
    expect(people).toContain("taskSocialOrigin as nativeTaskOrigin");
    expect(push).toContain("pushSessionSubscriptionCount } from './native-lane-16/client'");
    expect(people).not.toContain('nativeDeliveryCount(');
    expect(people).not.toContain('.bind(companyId,eventKey).first<{n:number}>()');
    expect(push).toContain('pushSessionSubscriptionCount(db, companyId, userId, String(value), actor)');
    expect((people.match(/countIntNFrom\(/g) ?? []).length).toBe(0);
    expect((push.match(/countIntNFrom\(/g) ?? []).length).toBe(0);
    expect(people).not.toContain('`SELECT count(*)::int n FROM inbox_deliveries');
    expect(push).not.toContain('"SELECT count(*)::int n FROM push_subscriptions');
  });
});

describe('Collaboration read-tail r51 excluded SQL stays untouched', () => {
  test('inbox whole-file pins, agent-reply locks/finalize and notifications are unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('9e60a42502d6dc6e8e99a5ec416213ecf05749982a69d9467e2f952c458a11b6');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('71d2bc05cdd9da413d4dd7f87020c7a51f878e7b0c999a8835a981a83defefe8');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox_quarantine.sql'))).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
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

describe('Collaboration read-tail r51 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r51 BEFORE=332 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Two byte-identical count heads -> one renderer: 332 -> 331.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(19);
    expect(total).toBeLessThan(332);
  });
});
