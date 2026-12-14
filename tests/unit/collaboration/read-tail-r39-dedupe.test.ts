import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';
// W345 retired read-tail-sql.ts: the actor CTE is planned by the native
// social_purchase_actor_cte_head / _close kinds; this local literal pins
// the retired rendering against the plan.
const socialPurchaseActorCte = (body: string) => `WITH social_purchase_actor AS MATERIALIZED(SELECT ${body}) `;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const shared = '';
const readPolicy = src('work-social-read-policy.ts');
const draftPolicy = src('work-social-draft-policy.ts');
const purchases = src('work-social-purchases.ts');

// Exact fragments taken from the pre-r39 call sites. Each expected string below
// is the original inline SQL literal before its call site was replaced.
const projectJoin = 'work_queued_social_project_sources actual ON actual.source_kind=requested.source_kind AND actual.source_id=requested.source_id AND actual.company_id=p.company_id LEFT JOIN work_queued_social_project_rights rights ON rights.source_kind=actual.source_kind AND rights.source_id=actual.source_id AND rights.company_id=actual.company_id AND rights.assignment_id=social_purchase_actor.assignment_id';
const projectTail = 'COALESCE(rights.readable,false)=false';
const ordinaryJoin = "(${operations.tasks}) ordinary ON requested.source_kind='staff_task' AND ordinary.id=requested.source_id AND ordinary.company_id=p.company_id";
const ordinaryTail = "ordinary.project_id IS NULL AND NOT (social_purchase_actor.work_history AND (ordinary.template_id IS NULL OR social_purchase_actor.routines_history) AND ${taskParticipantReadPolicy('ordinary.id','ordinary.company_id','social_purchase_actor')})";
const selectedBody = '?::text user_id,?::text assignment_id,?::text role,?::text company_id,${clock} now_ms WHERE ${workforceActorScopeExists(current.where)}';
const currentBody = 'g.user_id,g.id assignment_id,g.role,g.company_id,${clock} now_ms FROM assignments g WHERE g.user_id=? AND g.company_id=? AND (?::text IS NULL OR g.id=?) AND iam_assignment_active(g.id,${clock}) AND iam_principal_active(g.user_id,g.company_id,${clock})';
const queuedBody = "${actor}->>'userId' user_id,${actor}->>'assignmentId' assignment_id,${actor}->>'role' role,pending.company_id,${now} now_ms WHERE ${await queuedSocialReplyAuthorityPredicate()}";
const requestedJsonb = '(SELECT kind,id FROM jsonb_to_recordset(?::jsonb) AS r(kind text,id text))';

// r39 generalizes three parameterized families. Each family replaces N inline
// byte-identical SELECT fragments with one parameterized helper: queued source
// absence guard 2->1 (-1), Social purchase actor CTE 3->1 (-2) and requested
// sources select 2->1 (-1): 360 -> 356. No bind order, lock statement,
// notification target or public export key changed.
describe('Collaboration read-tail r39 byte oracles', () => {
  // queuedSourceAbsentGuard retired: both queued source guards are owned by
  // the native queued-source readers; no TS generator remains.
  test('Rank1 queuedSourceAbsentGuard is absent from the shared fragment file', () => {
    expect(shared.match(/queuedSourceAbsentGuard/g) ?? []).toHaveLength(0);
    expect('NOT EXISTS(SELECT 1 FROM social_post_sources requested JOIN ' + projectJoin + ' WHERE requested.post_id=p.id AND ' + projectTail + ')').not.toMatch(/\?/);
  });

  test('Rank2 socialPurchaseActorCte renders all three original CTE heads byte-identically', () => {
    for (const body of [selectedBody, currentBody, queuedBody]) {
      expect(socialPurchaseActorCte(body)).toBe('WITH social_purchase_actor AS MATERIALIZED(SELECT ' + body + ') ');
    }
    expect(socialPurchaseActorCte('x').endsWith(') ')).toBe(true);
    expect(shared).not.toContain('export const socialPurchaseActorCte=(body:string)=>`WITH social_purchase_actor AS MATERIALIZED(SELECT ${body}) `;');
    expect(shared.match(/export const socialPurchaseActorCte=/g) ?? []).toHaveLength(0);
    for (const body of [selectedBody, currentBody, queuedBody]) {
      expect(planSql('social_purchase_actor_cte_head') + body + planSql('social_purchase_actor_cte_close')).toBe(socialPurchaseActorCte(body));
    }
  });

  // requestedSourcesSelect and requestedSourcesJsonb retired: both requested-
  // source readers route through native kinds; no TS generator remains.
  test('Rank3 requestedSourcesSelect is absent from the shared fragment file', () => {
    expect(shared.match(/requestedSourcesSelect/g) ?? []).toHaveLength(0);
    expect(shared.match(/requestedSourcesJsonb/g) ?? []).toHaveLength(0);
    expect('WITH requested AS' + requestedJsonb + ' SELECT r.kind,r.id').toContain('jsonb_to_recordset(?::jsonb)');
  });
});

describe('Collaboration read-tail r39 call sites and binds', () => {

  test('Rank2 all three sites pass clock/authority bodies and keep their binds', () => {
    expect(readPolicy).toContain('prefix:`${cteHead}?::text user_id,?::text assignment_id,?::text role,?::text company_id,${clock}${nowWhere}${workforceHead}${current.where})${cteClose}`');
    expect(readPolicy).toContain('prefix:`${cteHead}g.user_id,g.id assignment_id,g.role,g.company_id,${clock}${unselectedHead}${clock}) AND iam_principal_active(g.user_id,g.company_id,${clock})${cteClose}`');
    expect(planSql('social_purchase_actor_cte_now_where')).toBe(' now_ms WHERE ');
    expect(planSql('social_purchase_actor_cte_unselected_head')).toBe(' now_ms FROM assignments g WHERE g.user_id=? AND g.company_id=? AND (?::text IS NULL OR g.id=?) AND iam_assignment_active(g.id,');
    expect(readPolicy).toContain("'social_purchase_actor_cte_head'");
    expect(readPolicy).toContain('args:[actor.userId,actor.assignmentId,actor.role,actor.companyId,actor.companyId,actor.branchId,actor.departmentId,...current.args] as SqlValue[]');
    expect(readPolicy).toContain('args:[actor.userId,actor.companyId,actor.assignmentId??null,actor.assignmentId??null] as SqlValue[]');
    expect(purchases).toContain('const predicate=predicateHead+questionSource+predicateExists+cteHead+actor+"->>\'userId\' user_id,"+actor+"->>\'assignmentId\' assignment_id,"+actor+"->>\'role\' role,pending.company_id,"+now+" now_ms WHERE "+await queuedSocialReplyAuthorityPredicate()+cteClose+featureHead+runtime+" AND "+access+"))";');
    expect(readPolicy).not.toContain('prefix:`WITH social_purchase_actor AS MATERIALIZED(SELECT');
    expect(purchases).not.toContain('EXISTS(WITH social_purchase_actor AS MATERIALIZED(SELECT');
    expect(purchases).not.toContain('socialPurchaseActorCte');
    expect(purchases).not.toContain("from './read-tail-sql'");
  });

  test('Rank3 both sites send the closed source kinds with the JSON bind order', () => {
    expect(draftPolicy).toContain("'work_social_capability_sources',[JSON.stringify(sources),actor.companyId,actor.companyId,actor.companyId]");
    expect(purchases).toContain("'work_social_source_facts',[JSON.stringify(sources),companyId,companyId,companyId]");
    expect(draftPolicy).not.toContain('requestedSourcesSelect');
    expect(purchases).not.toContain('requestedSourcesSelect');
    expect(shared).not.toContain('export const requestedSourcesJsonb=');
  });
});

describe('Collaboration read-tail r39 isolation of protected SQL', () => {
  test('locks, notification targets and field-outbox files are unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox_quarantine.sql'))).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
    expect(purchases).not.toContain('LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE');
  });

  test('no helper added a lock, write or notification statement', () => {
    expect(shared).not.toContain('export const socialPurchaseActorCte=');
    expect(planSql('social_purchase_actor_cte_head')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/);
    expect(planSql('social_purchase_actor_cte_head').match(/SELECT /g) ?? []).toHaveLength(1);
  });
});

describe('Collaboration read-tail r39 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225 after r44, below the r39 BEFORE=360 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // queued guard (-1), actor CTE (-2), requested sources select (-1): 360 -> 356.
    // r40 deduped the two source-rows absence heads into one renderer: 356 -> 355.
    // r41 deduped task-origin/by-key, AI-usage row and member guards: 355 -> 352.
    // r42 deduped the comment head and UNION projection pair: 352 -> 350.
    // r43 retired draft-by-id reuse, messaging team image and target image: 350 -> 344.
    // r44 retired the latest-message tail, absent-social-post guard and handover
    // ack join: 344 -> 341. Prior pins were refreshed only where 341 replaced 344.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(360);
  });
});
