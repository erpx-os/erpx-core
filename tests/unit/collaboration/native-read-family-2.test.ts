import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { audit } from '../../../scripts/testing/ts-sql-execution-audit';
import { nativeOwnerReadPlan } from '../../../modules/collaboration/server/src/adapters/native-owner-read';
/* Lane 247 retired messagingMemberExists and messagingTeamMemberGuard;
 * local oracles pin the retired bytes (mirrors the inlines above). */
const messagingMemberExists = (table: string, groupCol: string, groupRef: string) => `EXISTS(SELECT 1 FROM ${table} m WHERE m.${groupCol}=${groupRef} AND m.user_id=?)`;
const messagingTeamMemberGuard = (alias: string, teamRef: string, userRef: string) => `EXISTS(SELECT 1 FROM messaging_team_members${alias ? ` ${alias}` : ''} WHERE ${alias ? `${alias}.` : ''}team_id=${teamRef} AND ${alias ? `${alias}.` : ''}user_id=${userRef})`;
/* Lane 149 retired socialPostTopicExists, socialCommentTopicExists and
 * socialPostByIdPredicate; inlined as byte oracles for the native
 * social_text_tag_suggestions and social_*_guard kinds, mirroring
 * messagingCurrentAccountSql below. */
const socialPostTopicExists = (tag: string) => `EXISTS(SELECT 1 FROM social_post_topics pt WHERE pt.post_id=p.id AND pt.tag=${tag})`;
const socialCommentTopicExists = (tag: string) => `EXISTS(SELECT 1 FROM social_comment_topics ct JOIN social_comments c ON c.id=ct.comment_id WHERE c.post_id=p.id AND c.state='published' AND ct.tag=${tag})`;
const socialPostByIdPredicate = (predicate: string) => `SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND ${predicate}`;
import { messagingActiveAccountSql } from '@erpx/identity-access-server/public/collaboration-messaging-authorization';
/* Former organization messagingRoomOrganizationSql chain, inlined as the
 * byte oracle (lane 262 retirement); mirrors messagingManagedTeamOracle. */
const messagingRoomOrganizationSql = (alias: string, user: string) => `EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=${alias}.organization_node_id AND n.company_id=${alias}.company_id AND n.status='active' AND ${organizationMemberSql('n', user)})`;
import { sourceAccessSql } from '../../../modules/collaboration/server/src/public/social-source-policy';
/* Former identity-access messagingCurrentAccountSql literal, inlined as the
 * byte oracle for the native messaging_member_access_guard kind. */
const messagingCurrentAccountSql = `EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)`;
/* Former organization managed-team projection chain, inlined as the byte
 * oracle for the native messaging_team_read kind: messagingNodeExists over
 * n.company_id=<alias>.company_id with organizationMemberSql('n', user),
 * i.e. organizationChannelEngagementSql terminated by the assignments
 * EXISTS. Mirrors the helper oracles at lines 15-17 above. */
const organizationChannelAssignmentSql = `EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)`;
const organizationMemberSql = (node: string, user: string) => `EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id
    WHERE op.company_id=${node}.company_id AND op.user_id=${user} AND op.status='active' AND op.merged_into_id IS NULL
    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1
    AND (${node}.kind='company' OR (${node}.kind='branch' AND oe.branch_id=${node}.id) OR (${node}.kind='department' AND oe.department_id=${node}.id))
    AND ${organizationChannelAssignmentSql})`;
const messagingManagedTeamOracle = (alias: string, user: string) => `EXISTS(SELECT 1 FROM organization_nodes n WHERE n.company_id=${alias}.company_id AND n.kind='company' AND n.status='active' AND ${organizationMemberSql('n', user)})`;
const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (file: string) => readFileSync(resolve(root, 'adapters', file), 'utf8');
const planner = src('notification_statement.rs');
/* Lane 247 retired messagingRoomAccessSql; composed locally from the same
 * helpers (mirroring the helper oracles above) as the byte oracle. */
const access = `${await messagingActiveAccountSql('r')} AND ((r.organization_node_id IS NULL AND ((r.kind IN ('direct','group') AND ${messagingMemberExists('messaging_room_members','room_id','r.id')}) OR (r.kind='channel' AND ${messagingTeamMemberGuard('t','r.team_id','?')} AND (NOT r.private OR ${messagingMemberExists('messaging_room_members','room_id','r.id')})))) OR (r.organization_node_id IS NOT NULL AND ${messagingRoomOrganizationSql('r','?')}))`;
/** Native collaboration pin (notification_statement.rs) owns the home-read
 * cursor subquery; extract it from the front_unread_home_count literal,
 * mirroring native-read-family-3.test.ts, instead of restating it inline. */
const literal = (kind: string) => {
  const match = new RegExp(`^\\s+"${kind}" => ("(?:[^"\\\\]|\\\\.)*"),$`, 'm').exec(planner);
  if (!match) throw new Error(`MISSING_KIND:${kind}`);
  return JSON.parse(match[1]) as string;
};
const frontUnreadSql = literal('front_unread_home_count');
const homeReadCursorProjection = frontUnreadSql.slice(frontUnreadSql.lastIndexOf('p.created_at>') + 'p.created_at>'.length);

/** The nine fixed statements retired in family 2, rendered from the exact
 * pre-cutover helpers so the owner registry and its byte pin cannot drift.
 * messagingRoomByIdSql and messagingTeamAccessSql retired (lane 140): their
 * renders are inlined below as byte oracles, mirroring
 * messagingCurrentAccountSql above. */
const KINDS = {
  messaging_room_read: `SELECT r.* FROM messaging_rooms r WHERE r.id=? AND r.company_id=? AND ${access}`,
  messaging_room_access_guard: `EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=? AND r.company_id=? AND ${access})`,
  messaging_team_read: `SELECT t.* FROM messaging_teams t WHERE t.id=? AND t.company_id=? AND ((NOT t.organization_managed AND ${messagingMemberExists('messaging_team_members', 'team_id', 't.id')}) OR (t.organization_managed AND ${messagingManagedTeamOracle('t', '?')}))`,
  messaging_member_access_guard: messagingCurrentAccountSql,
  messaging_team_member_access_guard: `${messagingCurrentAccountSql} AND ${messagingTeamMemberGuard('', '?', '?')}`,
  social_text_tag_suggestions: `SELECT DISTINCT t.tag FROM social_topics t WHERE lower(t.tag) LIKE ? AND EXISTS(SELECT 1 FROM social_posts p WHERE p.company_id=? AND p.state='published' AND ${await sourceAccessSql()} AND (${socialPostTopicExists('t.tag')} OR ${socialCommentTopicExists('t.tag')})) ORDER BY t.tag LIMIT 12`,
  social_source_published_guard: `EXISTS(${socialPostByIdPredicate(`p.version=? AND p.state='published' AND ${await sourceAccessSql()}`)})`,
  work_social_published_audience_guard: socialPostByIdPredicate(await sourceAccessSql('p', '?::text')),
  front_unread_home_count: `SELECT count(*) AS count FROM social_posts p
    WHERE p.company_id=? AND p.state='published' AND p.linked_module IS NULL
    AND ${await sourceAccessSql()}
    AND (?::text IS NULL OR p.branch_id=? OR p.branch_id IS NULL)
    AND p.author_id<>? AND p.created_at<=?
    AND p.created_at>${homeReadCursorProjection}`,
} as const;

describe('Collaboration native read family 2 registry', () => {
  it('registers every fixed read and guard byte for byte', () => {
    for (const [kind, sql] of Object.entries(KINDS)) {
      // JSON.stringify escapes newlines and double quotes exactly as the Rust
      // registry literal does, so the pin compares bytes rather than shapes.
      expect(planner).toContain(`        "${kind}" => ${JSON.stringify(sql)},`);
      expect(sql).not.toMatch(/INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|FOR\s+UPDATE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('sends only a closed kind and ordered values to the owner plan route', async () => {
    process.env.ERPX_NATIVE_COLLABORATION_CONFIG = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44992',
      timeoutMs: 1000,
    });
    const bodies: Array<Record<string, unknown>> = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as Record<string, unknown>;
      bodies.push(body);
      return new Response(JSON.stringify({ data: { sql: KINDS.messaging_room_read, values: ['room-1', 'company-1', 'user-1'] } }), { status: 200 });
    }));
    const plan = await nativeOwnerReadPlan('company-1', 'messaging_room_read', ['room-1', 'company-1', 'user-1']);
    expect(plan).toEqual({ sql: KINDS.messaging_room_read, values: ['room-1', 'company-1', 'user-1'] });
    expect(bodies[0]).toMatchObject({ kind: 'messaging_room_read', valuesJson: '["room-1","company-1","user-1"]' });
    expect(JSON.stringify(bodies[0])).not.toContain('SELECT');
  });
  afterEach(() => {
    delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
    vi.unstubAllGlobals();
  });
});

describe('Collaboration native read family 2 callers', () => {
  it('routes the Messaging room, team and member reads through owner kinds', () => {
    const read = src('messaging-read.ts');
    expect(read).toContain("nativeOwnerReadFirst<MessagingRoom>(db, companyId, 'messaging_room_read', [id, companyId, ...value])");
    expect(read).not.toContain('messagingRoomByIdSql');
    const messaging = src('messaging.ts');
    expect(messaging).toContain("'messaging_room_access_guard', key, value, [roomId, companyId, ...value2]");
    expect(messaging).toContain("nativeOwnerReadFirst<MessagingTeam>(db, companyId, 'messaging_team_read', [id, companyId, userId, userId2])");
    expect(messaging).toContain("teamId ? 'messaging_team_member_access_guard' : 'messaging_member_access_guard', key, value, [companyId, id, ...value2]");
    for (const retired of ['messagingRoomByIdSql', 'messagingTeamAccessSql', 'messagingCurrentAccountSql', 'messagingManagedTeamSql', 'messagingTeamMemberGuard']) {
      expect(messaging).not.toContain(retired);
    }
  });

  it('routes the Social tag, source and Home-count reads through owner kinds', () => {
    expect(src('social-text.ts')).toContain("nativeOwnerReadAll<{\n                tag: string;\n            }>(db, 'system', 'social_text_tag_suggestions', [value, companyId, userId, now, now2])");
    expect(src('social-source.ts')).toContain("nativeCollaborationGuard(db, 'system', 'social_source_published_guard', key, step, [id, company_id, version, user, now, now2])");
    expect(src('work-social-purchases.ts')).toContain("nativeOwnerReadFirst(database,actor.companyId,'work_social_published_audience_guard',[postId,actor.companyId,actor.userId,now,now,actor.assignmentId])");
    expect(src('work-ui-home-counts.ts')).toContain("nativeOwnerReadFirst<{ count: number }>(db, actor.companyId, 'front_unread_home_count',");
    expect(src('social-text.ts')).not.toContain("SELECT DISTINCT t.tag FROM social_topics");
    expect(src('work-ui-home-counts.ts')).not.toContain('SELECT count(*) AS count FROM social_posts');
    expect(src('social-text.ts')).not.toContain('socialPostTopicExists');
    expect(src('social-source.ts')).not.toContain('socialPostByIdPredicate');
  });

  it('leaves only the exact dynamic purchase/scope/queue/lock residuals', () => {
    const findings = audit().filter(finding => finding.path.startsWith('modules/collaboration/'));
    expect(findings).toHaveLength(0);
    const counts = Object.fromEntries([...new Set(findings.map(finding => finding.path))].sort().map(path => [
      path.replace('modules/collaboration/server/src/adapters/', ''),
      findings.filter(finding => finding.path === path).length,
    ]));
    expect(counts).toEqual({});
    const locked = findings.filter(finding => /LOCK TABLE|FOR UPDATE/.test(finding.snippet));
    expect(locked.map(finding => finding.line).sort((left, right) => left - right)).toEqual([]);
  }, 180_000);
});
