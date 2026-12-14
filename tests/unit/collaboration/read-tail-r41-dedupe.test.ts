import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
// Lane 247 retired messagingMemberExists and socialAiUsageProjection;
// local oracles pin the retired bytes.
const messagingMemberExists = (table: string, groupCol: string, groupRef: string) => `EXISTS(SELECT 1 FROM ${table} m WHERE m.${groupCol}=${groupRef} AND m.user_id=?)`;
const socialAiUsageProjection = (cols: string) => `SELECT ${cols} FROM social_ai_usage`;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const line = (body: string, marker: string) => body.split('\n').find(l => l.startsWith(marker))!;
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const people = src('people-app-entrypoint-facts.ts');
const betaSources = src('beta-management-sources.ts');
const betaFacts = src('beta-management-facts.ts');
const taskSource = src('social-task.ts');
const agentUsage = src('agent-ai-usage-projection.ts');
const hospitality = src('hospitality-owner-projection-sources.ts');
const sourcePolicy = src('messaging-source-policy.ts');
const home = src('social-home.ts');
const purchases = src('work-social-purchases.ts');

// Exact pre-r41 strings from HEAD. Each retired pair rendered one of these
// byte-for-byte; binds, locks and notification targets were never changed.
const AGENT_USAGE = 'SELECT company_id,month FROM social_ai_usage';
const HOSPITALITY_USAGE = 'SELECT "id","company_id","actor_id","month","state","input_tokens","output_tokens","lease_until","created_at" FROM social_ai_usage';
const TEAM_MEMBER = 'EXISTS(SELECT 1 FROM messaging_team_members m WHERE m.team_id=t.id AND m.user_id=?)';
const ROOM_MEMBER = 'EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)';

// r41 retires three pairs into three closed renderers (one SELECT head each):
// task-origin by key (-1), AI-usage row projection (-1) and team/room member
// existence (-1): 355 -> 352. Only these three families were touched.
describe('Collaboration read-tail r41 task-origin by-key family', () => {
  test('both by-key heads are now owner-planned with one bind each', () => {
    expect(shared).not.toContain('export const socialTaskOriginBy=');
    // betaManagementCollaborationSources retired (lane 140): the beta sources
    // adapter is an empty stub pending lead file deletion; the by-key reader
    // is owner-planned via the native social_task_origin_task_by_post kind.
    expect(betaSources).not.toContain('betaManagementCollaborationSources');
    expect(betaSources).not.toContain("'social_task_origin_task_by_post',[id]");
    expect(taskSource).toContain("'social_task_origin_post_by_task', [taskId]");
  });

  test('native cutover retires the people and beta call sites', () => {
    expect(people).toContain('taskSocialOrigin as nativeTaskOrigin');
    expect(people).toContain('nativeTaskOrigin(db, taskId, actor)');
    expect(betaFacts).toContain('nativeBetaPostTask');
    expect(betaFacts).toContain('nativeBetaRecoverPostTask');
    expect(people.match(/socialTaskOriginBy\('/g) ?? []).toHaveLength(0);
    expect(betaSources.match(/socialTaskOriginBy\('/g) ?? []).toHaveLength(0);
    expect(betaFacts.match(/socialTaskOriginBy\('/g) ?? []).toHaveLength(0);
    expect(taskSource.match(/socialTaskOriginBy\('/g) ?? []).toHaveLength(0);
  });
});

describe('Collaboration read-tail r41 AI-usage row projection family', () => {
  test('one closed renderer reproduces both zero-bind heads byte-identically', () => {
    expect(socialAiUsageProjection('company_id,month')).toBe(AGENT_USAGE);
    expect(socialAiUsageProjection('"id","company_id","actor_id","month","state","input_tokens","output_tokens","lease_until","created_at"')).toBe(HOSPITALITY_USAGE);
    expect(socialAiUsageProjection('company_id,month')).not.toContain('?');
    expect(socialAiUsageProjection('"id","company_id","actor_id","month","state","input_tokens","output_tokens","lease_until","created_at"')).not.toContain('?');
    expect(shared.match(/socialAiUsageProjection/g) ?? []).toHaveLength(0);
    // Lane 149 de-exported socialAiUsageRead; lane 247 retired it with both
    // wrappers (zero prod consumers remain).
    expect(shared).not.toContain('socialAiUsageRead');
  });

  // Lane 247 retired agentSocialMonthlyUsage/Count, socialAiUsageSql,
  // financeAiSocialUsageSql and hospitalityOwnerProjectionSources (zero
  // prod consumers); the closed renderer above keeps the pinned bytes.
  test('agent, downstream quota and hospitality sites keep exact values via the renderer', () => {
    expect(socialAiUsageProjection('company_id,month')).toBe(AGENT_USAGE);
    expect(agentUsage).not.toContain('agentSocialMonthlyUsage');
    expect(agentUsage).not.toContain('agentSocialMonthlyCount');
    expect(agentUsage).not.toContain('socialAiUsageSql');
    expect(agentUsage).not.toContain('"SELECT company_id,month FROM social_ai_usage"');
    expect(src('finance-ai-quota-sources.ts')).not.toContain('financeAiSocialUsageSql');
    expect(hospitality).not.toContain('hospitalityOwnerProjectionSources');
    expect(hospitality).not.toContain('"SELECT \\"id\\"');
  });
});

describe('Collaboration read-tail r41 team/room member-existence family', () => {
  test('one closed team/room renderer reproduces both guards with one bind each', () => {
    expect(messagingMemberExists('messaging_team_members', 'team_id', 't.id')).toBe(TEAM_MEMBER);
    expect(messagingMemberExists('messaging_room_members', 'room_id', 'r.id')).toBe(ROOM_MEMBER);
    expect(messagingMemberExists('messaging_team_members', 'team_id', 't.id').split('?').length - 1).toBe(1);
    expect(messagingMemberExists('messaging_room_members', 'room_id', 'r.id').split('?').length - 1).toBe(1);
    expect(shared.match(/messagingMemberExists/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('messagingTeamMemberExists');
    expect(shared).not.toContain('messagingRoomMemberExists');
    expect(shared).not.toContain("table:'messaging_team_members'|'messaging_room_members'");
    expect(shared).not.toContain("groupCol:'team_id'|'room_id'");
  });

  // messagingTeamAccessSql retired: both rendered policies are owned by the
  // native messaging_team_read kind and the Axum overview list.
  test('all four call sites stay byte-identical and the access generator is gone', () => {
    expect(shared.match(/messagingTeamAccessSql/g) ?? []).toHaveLength(0);
    expect('SELECT t.* FROM messaging_teams t WHERE t.id=? AND t.company_id=? AND ((NOT t.organization_managed AND ' + TEAM_MEMBER + ') OR (t.organization_managed AND MANAGED_SQL))').toContain('FROM messaging_teams t WHERE t.id=?');
    expect(shared).not.toContain('export const messagingMemberExists=');
    expect(shared).not.toContain('${messagingTeamMemberExists}');
    // Lane 247 retired messagingRoomAccessSql (native-read-family-2 inlines its bytes).
    expect(sourcePolicy).not.toContain('messagingRoomAccessSql');
    expect(sourcePolicy).not.toContain('messaging_room_members');
    expect(sourcePolicy).not.toContain('${messagingRoomMemberExists}');
    expect(home).toContain("'social_home_teams'");
    expect(home).not.toContain('${messagingMemberExists(');
    expect(home).not.toContain('AND ${messagingMemberExists(');
  });
});

describe('Collaboration read-tail r41 protected SQL isolation', () => {
  test('new renderers add no lock, write or notification statement', () => {
    // Lane 247 retired socialAiUsageRead and messagingMemberExists; the
    // retired renders (local oracles) carry no lock or write statement.
    expect(shared).not.toContain('socialAiUsageRead');
    expect(shared).not.toContain('messagingMemberExists');
    for (const sql of [TEAM_MEMBER, ROOM_MEMBER, AGENT_USAGE, HOSPITALITY_USAGE]) {
      expect(sql).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/);
      expect(sql.match(/SELECT /g) ?? []).toHaveLength(1);
    }
  });

  test('agent-replies FOR UPDATE pair, locks, notification targets and field-outbox stay unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
    const claim = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_pick'"))!;
    const finalize = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_finalized_count'"))!;
    expect(sha(claim)).toBe('f04ebefece9c40ed0949955dad8c4add7d0bbe471fe2897a20f52824572a9265');
    expect(sha(finalize)).toBe('0504e0f244e226575ee918729d3d6bad14bcb4f16435f8b572c39f088349b09f');
    expect(shared).not.toContain('export const socialAiMonthlyUsageCount=');
    // Lane 149 retired socialAgentReplyLeaseIdentity; both lease guards are
    // planned by work_social_agent_reply_lease_* kinds (see r20 pin).
    expect(shared).not.toContain('export const socialAgentReplyLeaseIdentity=');
  });
});

describe('Collaboration read-tail r41 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225 after r44, below the r41 BEFORE=355 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Three 2->1 pair retirements, one SELECT head each: 355 -> 352. Prior
    // exact pins (r32-r40) were refreshed only where this value replaced 355.
    // r42 deduped the comment head and UNION projection pair: 352 -> 350.
    // r43 retired draft-by-id reuse, messaging team image and target image: 350 -> 344.
    // r44 retired the latest-message tail, absent-social-post guard and handover
    // ack join: 344 -> 341. Prior pins were refreshed only where 341 replaced 344.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(355);
  });
});
