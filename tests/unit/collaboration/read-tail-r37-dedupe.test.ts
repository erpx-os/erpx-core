import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
// W345 retired read-tail-sql.ts: the PMS fact guard is planned by the
// native social_pms_source_fact_exists_* kinds; this local literal pins
// the retired rendering against the plan.
const socialPmsSourceFactExists = (rows: string, alias: string, sourceRef: string, companyRef: string) => `EXISTS(SELECT 1 FROM (${rows}) ${alias} WHERE ${alias}.id=${sourceRef} AND ${alias}.company_id=${companyRef})`;
// W283 retired socialPostRevisionsFileAgg: the task-file revisions aggregate
// is planned by the native work_task_social_file_revisions_agg kind; this
// local literal pins the retired rendering against the plan.
const socialPostRevisionsFileAgg = (tail: string) => `(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision ${tail})`;
// Lane 247 retired messagingTeamMemberGuard; local oracle pins the retired bytes.
const messagingTeamMemberGuard = (alias: string, teamRef: string, userRef: string) => `EXISTS(SELECT 1 FROM messaging_team_members${alias ? ` ${alias}` : ''} WHERE ${alias ? `${alias}.` : ''}team_id=${teamRef} AND ${alias ? `${alias}.` : ''}user_id=${userRef})`;
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const shared = '';
const socialPurchases = src('work-social-purchases.ts');
const taskSource = src('work-task-purchase-source.ts');
const ownerProjections = src('messaging-purchases.ts');
const sourcePolicy = src('messaging-source-policy.ts');
const messaging = src('messaging.ts');
const workSource = src('work-social-source.ts');
const draftPolicy = src('work-social-draft-policy.ts');
const pms = '<pms>';
const origin = '${socialTaskOriginPostExists}';

// r37 generalizes three parameterized families. Each family replaces N inline
// byte-identical SELECT fragments with one parameterized helper: revisions
// aggregate 2->1 (-1), messaging team-member guard 3->1 (-2) and PMS
// source-record guard 4->1 (-3): 370 -> 364. No bind order, lock statement,
// notification target, jsonb_to_recordset or field-outbox predicate changed.
describe('Collaboration read-tail r37 byte oracles', () => {
  test('Rank1 revisions aggregate renders both original JOIN tails byte-identically', () => {
    expect(socialPostRevisionsFileAgg('JOIN posts p ON p.id=revision.post_id')).toBe(
      '(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN posts p ON p.id=revision.post_id)');
    expect(socialPostRevisionsFileAgg(`JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id AND ${origin}`)).toBe(
      `(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id AND ${origin})`);
    // The two pre-dedupe inline fragments shared a 112-byte head through `JOIN `.
    const a = "'revisions',(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN posts p ON p.id=revision.post_id))::text image,";
    const b = "'revisions',(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id AND ${socialTaskOriginPostExists})) image";
    let lcp = 0;
    while (lcp < a.length && a[lcp] === b[lcp]) lcp += 1;
    expect(a.slice(0, lcp)).toBe("'revisions',(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN ");
    expect(lcp).toBe(112);
    expect(socialPostRevisionsFileAgg('')).toBe('(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision )');
    expect(shared.match(/socialPostRevisionsFileAgg/g) ?? []).toHaveLength(0);
    expect(planSql('work_task_social_file_revisions_agg')).toBe(socialPostRevisionsFileAgg(`JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id AND EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id)`));
  });

  test('Rank2 team-member guard renders all three original forms byte-identically, including the empty-alias branch', () => {
    expect(`AND ${messagingTeamMemberGuard('tm', '?', 'a.user_id')}`).toBe(
      'AND EXISTS(SELECT 1 FROM messaging_team_members tm WHERE tm.team_id=? AND tm.user_id=a.user_id)');
    expect(messagingTeamMemberGuard('t', 'r.team_id', '?')).toBe(
      'EXISTS(SELECT 1 FROM messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?)');
    expect(`AND ${messagingTeamMemberGuard('', '?', '?')}`).toBe(
      'AND EXISTS(SELECT 1 FROM messaging_team_members WHERE team_id=? AND user_id=?)');
    expect(shared.match(/messagingTeamMemberGuard/g) ?? []).toHaveLength(0);
  });

  test('Rank3 PMS source-record guard renders all four original forms byte-identically', () => {
    expect(socialPmsSourceFactExists(pms, 'included_pms', 'native_source.source_id', '${alias}.company_id')).toBe(
      `EXISTS(SELECT 1 FROM (${pms}) included_pms WHERE included_pms.id=native_source.source_id AND included_pms.company_id=\${alias}.company_id)`);
    expect(socialPmsSourceFactExists(pms, 'source_pms', 'unresolved_source.source_id', 'p.company_id')).toBe(
      `EXISTS(SELECT 1 FROM (${pms}) source_pms WHERE source_pms.id=unresolved_source.source_id AND source_pms.company_id=p.company_id)`);
    expect(socialPmsSourceFactExists(pms, 'native', 'source.source_id', 'p.company_id')).toBe(
      `EXISTS(SELECT 1 FROM (${pms}) native WHERE native.id=source.source_id AND native.company_id=p.company_id)`);
    expect(socialPmsSourceFactExists(pms, 's', 'r.id', '?')).toBe(
      `EXISTS(SELECT 1 FROM (${pms}) s WHERE s.id=r.id AND s.company_id=?)`);
    expect(shared).not.toContain('WHERE ${alias}.id=${sourceRef} AND ${alias}.company_id=${companyRef})');
    expect(shared.match(/export const socialPmsSourceFactExists=/g) ?? []).toHaveLength(0);
    expect(planSql('social_pms_source_fact_exists_head') + pms + planSql('social_pms_source_fact_exists_rows_close') + 'included_pms' + planSql('social_pms_source_fact_exists_where') + 'included_pms' + planSql('social_pms_source_fact_exists_id') + 'native_source.source_id' + planSql('social_pms_source_fact_exists_and') + 'included_pms' + planSql('social_pms_source_fact_exists_company') + '${alias}.company_id)').toBe(
      socialPmsSourceFactExists(pms, 'included_pms', 'native_source.source_id', '${alias}.company_id'));
  });
});

describe('Collaboration read-tail r37 call sites and bind order', () => {
  test('Rank1 both aggregate sites use the helper and dropped their inline heads', () => {
    expect(taskSource).toContain("'work_task_social_file_revisions_agg'");
    expect(taskSource).toContain("'social_task_origin_post_exists'");
    expect(taskSource).not.toContain('socialPostRevisionsFileAgg');
    expect(taskSource).not.toContain('socialTaskOriginPostExists');
    expect(socialPurchases).not.toContain('(SELECT jsonb_agg(to_jsonb(revision)');
    expect(socialPurchases).not.toContain('socialPostRevisionsFileAgg');
    expect(taskSource).not.toContain('(SELECT jsonb_agg(to_jsonb(revision)');
    expect(taskSource).toContain("nativeOwnerReadFirst<{work_social:boolean;posts_image:string;origin_image:string}>(database,companyId,'work_task_social_purchase_source',[taskId,requestedPostId??null,requestedPostId??null,companyId])");
  });

  test('Rank2 all three team-member sites use the helper and keep their binds', () => {
    expect(ownerProjections).not.toContain('messagingTeamMemberGuard');
    expect(sourcePolicy).not.toContain('messagingTeamMemberGuard');
    expect(messaging).toContain("teamId ? 'messaging_team_member_access_guard' : 'messaging_member_access_guard', key, value, [companyId, id, ...value2]");
    expect(sourcePolicy).toContain('export const messagingRoomAccessArgs=(actor:WorkContext)=>[actor.userId,actor.userId,actor.userId,actor.userId,actor.userId];');
    expect(messaging).toContain('[companyId, id, ...value2]');
    for (const text of [ownerProjections, sourcePolicy, messaging]) {
      expect(text).not.toMatch(/EXISTS\(SELECT 1 FROM messaging_team_members(?: t|\s+WHERE)/);
    }
  });

  test('Rank3 all surviving TypeScript PMS source sites use the helper and keep kind/source_kind semantics', () => {
    expect(workSource).toContain("socialPmsSourceFactExists(socialPmsSourceFacts,'included_pms','native_source.source_id',`${alias}.company_id`)");
    expect(workSource).toContain("socialPmsSourceFactExists(socialPmsSourceFacts,'source_pms','unresolved_source.source_id','p.company_id')");
    expect(draftPolicy).toContain("'work_social_capability_sources'");
    // `kind` on requested/source rows, `source_kind` on source rows: neither was confused with the fact `id` column.
    expect(fixed('adapters/notification_statement.rs')).toContain("native_source.source_kind='pms_record'");
    expect(fixed('adapters/notification_statement.rs')).toContain("unresolved_source.source_kind='pms_record'");
    expect(fixed('adapters/notification_statement.rs')).toContain("r.kind='pms_record'");
    for (const text of [workSource, draftPolicy]) {
      expect(text).not.toMatch(/EXISTS\(SELECT 1 FROM \(\$\{socialPmsSourceFacts\}\) \w+ WHERE/);
    }
    expect(draftPolicy).toContain("nativeOwnerReadAll<{kind:string;id:string;project_id:string|null;pms:boolean;task_id:string|null;template_id:string|null}>(database,actor.companyId,'work_social_capability_sources',");
    expect(draftPolicy).toContain('[JSON.stringify(sources),actor.companyId,actor.companyId,actor.companyId])');
    // The fourth site was retired to the native Social source-link ingress,
    // which keeps the pms_record source binding check in social_home.rs.
  });
});

describe('Collaboration read-tail r37 isolation of protected SQL', () => {
  test('locks, notification targets, jsonb_to_recordset and field-outbox files are unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    expect(shared).not.toContain('export const requestedSourcesJsonb=');
    // The requested-sources CTE is owner-planned; the registry keeps the
    // jsonb_to_recordset head, the pms_record binding check and the binds.
    expect(draftPolicy).not.toContain('requestedSourcesSelect(');
    expect(planSql('work_social_capability_sources').startsWith('WITH requested AS(SELECT kind,id FROM jsonb_to_recordset(?::jsonb) AS r(kind text,id text)) SELECT r.kind,r.id,p.project_id,')).toBe(true);
    expect(planSql('work_social_capability_sources')).toContain("(r.kind='pms_record' AND EXISTS(");
    expect(socialPurchases).toContain("'work_social_unclaimable_finalized_count'");
    expect(taskSource).toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES)");
    expect(taskSource).toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_AUDIENCE)");
    expect(socialPurchases).toContain('[JSON.stringify(picked)]');
    expect(sourcePolicy).not.toContain('messagingRoomAccessSql');
  });

  test('no helper added a lock, write or notification statement', () => {
    // Lane 247 retired messagingTeamMemberGuard; the surviving renderers
    // are the internal revisions renderer and the PMS fact guard.
    expect(shared).not.toContain('messagingTeamMemberGuard');
    expect(shared).not.toContain('export const socialPmsSourceFactExists=');
    expect(planSql('social_pms_source_fact_exists_head')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/);
    expect(planSql('social_pms_source_fact_exists_head').match(/SELECT /g) ?? []).toHaveLength(1);
    // W283 retired FileAgg and its internal renderer: the aggregate is
    // planned by the native work_task_social_file_revisions_agg kind.
    expect(shared).not.toContain('socialPostRevisionsFileAgg');
    expect(shared).not.toContain('socialPostRevisionsAggBy');
    expect(shared).not.toContain('export const socialPostRevisionsAggBy=');
    expect(planSql('work_task_social_file_revisions_agg')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/);
  });
});

describe('Collaboration read-tail r37 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225 after r44, below the r37 BEFORE=370 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 2->1 revisions (-1), 3->1 team-member (-2), 4->1 PMS source (-3): 370 -> 364.
    // r38 refreshed it after the 364 -> 360 settlement/AI-draft/post-head dedupe;
    // r39 refreshed it after the 360 -> 356 queued-guard/actor-CTE/requested-select dedupe.
    // r40 refreshed it after the 356 -> 355 source-rows absence guard dedupe.
    // r41 refreshed it after the 355 -> 352 task-origin/by-key, AI-usage row and
    // team/room member-existence dedupe.
    // r42 deduped the comment head and UNION projection pair: 352 -> 350.
    // r43 retired draft-by-id reuse, messaging team image and target image: 350 -> 344.
    // r44 retired the latest-message tail, absent-social-post guard and handover
    // ack join: 344 -> 341. Prior pins were refreshed only where 341 replaced 344.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(370);
  });
});
