import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';

const adapters = resolve(__dirname, '../../../modules/collaboration/server/src/adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const planner = src('notification_statement.rs');

const KINDS = [
  'social_purchase_actor_feature_head',
  'social_purchase_actor_exists_head',
  'social_purchase_actor_cte_head',
  'social_purchase_actor_cte_close',
  'work_task_social_purchase_predicate_head',
  'workforce_actor_scope_exists_head',
  'project_purchase_source_absent_head',
  'project_purchase_source_absent_join',
  'project_purchase_source_absent_tail',
  'social_post_source_pms_guard_head',
  'social_post_source_pms_guard_mid',
  'social_pms_source_fact_exists_head',
  'social_pms_source_fact_exists_rows_close',
  'social_pms_source_fact_exists_where',
  'social_pms_source_fact_exists_id',
  'social_pms_source_fact_exists_and',
  'social_pms_source_fact_exists_company',
  'social_task_origin_guard_head',
  'social_purchase_actor_cte_now_where',
  'social_purchase_actor_cte_unselected_head',
  'project_purchase_source_absent_wrap_head',
  'social_task_origin_guard_not_exists_head',
  'social_task_origin_guard_join',
  'social_task_origin_guard_where',
  'social_task_origin_guard_body_head',
  'social_source_access_audience_participants_arm',
  'social_source_access_audience_team_arm',
  'social_source_access_audience_project_arm',
  'work_social_native_post_excluded_head',
  'work_social_native_post_excluded_close',
  'work_social_queued_reply_actor_user_id',
  'work_social_queued_reply_actor_assignment_id',
  'work_social_queued_reply_actor_role_company',
  'work_social_queued_reply_access_and',
  'work_social_queued_reply_predicate_close',
] as const;

const lockRe = /INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|FOR\s+UPDATE|LOCK\s+TABLE|pg_advisory/i;

describe('Social purchase-actor fragments on the native planner (W329, W345)', () => {
  it('all fragments are owner-registered and read-only', () => {
    for (const kind of KINDS) {
      expect(planner).toContain(`"${kind}" =>`);
      const line = planner.split('\n').find(l => l.includes(`"${kind}" =>`))!;
      expect(line).not.toMatch(lockRe);
    }
    expect(planSql('social_purchase_actor_feature_head')).toContain('SELECT ');
    expect(planSql('social_purchase_actor_exists_head')).toContain('EXISTS(SELECT ');
    expect(planSql('social_purchase_actor_cte_head')).toContain('SELECT ');
    expect(planSql('social_purchase_actor_cte_close')).toBe(') ');
    expect(planSql('work_task_social_purchase_predicate_head')).toContain('EXISTS(SELECT ');
    expect(planSql('workforce_actor_scope_exists_head')).toContain('EXISTS(SELECT ');
    expect(planSql('project_purchase_source_absent_head')).toBe('SELECT 1 FROM (');
    expect(planSql('social_post_source_pms_guard_head')).toContain('NOT EXISTS(SELECT ');
    expect(planSql('social_pms_source_fact_exists_head')).toBe('EXISTS(SELECT 1 FROM (');
    expect(planSql('social_task_origin_guard_head')).toBe('SELECT 1 FROM social_task_origins ');
  });

  it('head/body compositions reproduce the retired TS helpers byte for byte', () => {
    expect(planSql('social_purchase_actor_feature_head') + 'PREDICATE').toBe(
      'SELECT 1 FROM social_purchase_actor WHERE PREDICATE',
    );
    expect(planSql('social_purchase_actor_exists_head') + 'PREDICATE)').toBe(
      'EXISTS(SELECT 1 FROM social_purchase_actor WHERE PREDICATE)',
    );
    expect(
      planSql('social_purchase_actor_cte_head') + 'BODY' + planSql('social_purchase_actor_cte_close'),
    ).toBe('WITH social_purchase_actor AS MATERIALIZED(SELECT BODY) ');
    expect(planSql('work_task_social_purchase_predicate_head') + 'post.native_social)').toBe(
      'EXISTS(SELECT 1 FROM social_task_origins origin JOIN social_posts post ON post.id=origin.post_id AND post.company_id=t.company_id WHERE origin.task_id=t.id AND post.native_social)',
    );
    // W345: workforceActorScopeExists
    expect(planSql('workforce_actor_scope_exists_head') + 'WHERE_CLAUSE)').toBe(
      'EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE WHERE_CLAUSE)',
    );
    expect(planSql('workforce_actor_scope_exists_head').split('?').length - 1).toBe(3);
    // W345: projectPurchaseSourceAbsent
    expect(
      planSql('project_purchase_source_absent_head') + 'SRC' +
      planSql('project_purchase_source_absent_join') + 'PURCH' +
      planSql('project_purchase_source_absent_tail') + 'PREDICATE)',
    ).toBe(
      'SELECT 1 FROM (SRC) source JOIN (PURCH) social_project_source ON social_project_source.source_kind=source.kind AND social_project_source.source_id=source.id AND social_project_source.company_id=p.company_id WHERE NOT (PREDICATE)',
    );
    // W345: socialPostSourcePmsGuard
    expect(
      planSql('social_post_source_pms_guard_head') + 'p' +
      planSql('social_post_source_pms_guard_mid') + 'TAIL)',
    ).toBe("NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'TAIL)");
    // W345: socialPmsSourceFactExists
    expect(
      planSql('social_pms_source_fact_exists_head') + 'ROWS' +
      planSql('social_pms_source_fact_exists_rows_close') + 'ALIAS' +
      planSql('social_pms_source_fact_exists_where') + 'ALIAS' +
      planSql('social_pms_source_fact_exists_id') + 'SRC' +
      planSql('social_pms_source_fact_exists_and') + 'ALIAS' +
      planSql('social_pms_source_fact_exists_company') + 'COMP)',
    ).toBe('EXISTS(SELECT 1 FROM (ROWS) ALIAS WHERE ALIAS.id=SRC AND ALIAS.company_id=COMP)');
    // W345: socialTaskOriginGuard
    expect('NOT EXISTS(' + planSql('social_task_origin_guard_head') + 'task_read_originTAIL').toBe(
      'NOT EXISTS(SELECT 1 FROM social_task_origins task_read_originTAIL',
    );
  });

  it('fam18 task-origin guard and audience arms reproduce the retired TS literals byte for byte', () => {
    const guard = (company: string, task: string) =>
      planSql('social_task_origin_guard_not_exists_head') + planSql('social_task_origin_guard_head') +
      planSql('social_task_origin_guard_join') + company + planSql('social_task_origin_guard_where') + task +
      planSql('social_task_origin_guard_body_head') + 'PFX' + planSql('social_purchase_actor_feature_head') + 'W' + '\n AND ACC)))';
    expect(guard('t.company_id', 't.id')).toBe(
      `NOT EXISTS(SELECT 1 FROM social_task_origins task_read_origin\n LEFT JOIN social_posts p ON p.id=task_read_origin.post_id AND p.company_id=t.company_id\n WHERE task_read_origin.task_id=t.id AND (p.id IS NULL OR p.state<>'published'\n OR NOT EXISTS(PFXSELECT 1 FROM social_purchase_actor WHERE W\n AND ACC)))`,
    );
    expect(guard('?', '?')).toContain('p.company_id=?\n WHERE task_read_origin.task_id=? AND (p.id IS NULL');
    const alias = 'p';
    const audience =
      `    ${alias}.audience_kind IS NULL OR ${alias}.audience_kind IN ('company','branch','department')
    OR (${alias}${planSql('social_source_access_audience_participants_arm')}${planSql('social_source_access_participants_head')}${alias}${planSql('social_source_access_participants_tail')}
    OR (${alias}${planSql('social_source_access_audience_team_arm')}${planSql('social_source_access_team_head')}${alias}${planSql('social_source_access_team_mid')}${alias}${planSql('social_source_access_team_tail')}
    OR (${alias}${planSql('social_source_access_audience_project_arm')}<PROJ>))
`;
    expect(audience).toBe(
      `    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')
    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))
    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (p.audience_kind='project' AND EXISTS(\n      <PROJ>))
`,
    );
    expect(planSql('project_purchase_source_absent_wrap_head')).toBe('NOT EXISTS(');
    expect(planSql('social_purchase_actor_exists_head')).toBe(
      'EXISTS(' + planSql('social_purchase_actor_feature_head'),
    );
  });

  it('fam19 queued-reply glue and native-post NOT tail reproduce the retired TS literals byte for byte', () => {
    const actor = 'pending.actor_json::jsonb';
    const queued = '<HEAD><QUESTION><EXISTS><CTE_HEAD>' + actor +
      planSql('work_social_queued_reply_actor_user_id') + actor +
      planSql('work_social_queued_reply_actor_assignment_id') + actor +
      planSql('work_social_queued_reply_actor_role_company') +
      '<NOW>' + planSql('social_purchase_actor_cte_now_where') +
      '<AUTHORITY><CTE_CLOSE><FEATURE_HEAD><RUNTIME>' +
      planSql('work_social_queued_reply_access_and') + '<ACCESS>' +
      planSql('work_social_queued_reply_predicate_close');
    expect(queued).toBe('<HEAD><QUESTION><EXISTS><CTE_HEAD>' +
      actor + "->>'userId' user_id," + actor + "->>'assignmentId' assignment_id," +
      actor + "->>'role' role,pending.company_id," +
      '<NOW> now_ms WHERE <AUTHORITY><CTE_CLOSE><FEATURE_HEAD><RUNTIME> AND <ACCESS>))');
    const tail = (alias: string) =>
      `${alias}${planSql('work_social_native_post_excluded_head')}INCLUDED${planSql('work_social_native_post_excluded_close')}`;
    expect(tail('p')).toBe('p.id AND NOT (INCLUDED)))');
    expect(tail('post')).toBe('post.id AND NOT (INCLUDED)))');
    const purchases = src('work-social-purchases.ts');
    expect(purchases).toContain("'work_social_queued_reply_actor_user_id'");
    expect(purchases).toContain("'work_social_queued_reply_predicate_close'");
    expect(purchases).toContain("'social_purchase_actor_cte_now_where'");
    const workSource = src('work-social-source.ts');
    expect(workSource).toContain("'work_social_native_post_excluded_head'");
    expect(workSource).toContain("'work_social_native_post_excluded_close'");
    expect(workSource).not.toContain('.id AND NOT (');
    const purchase = src('work-task-purchase-source.ts');
    expect(purchase).not.toMatch(/\bWHERE\b/);
    expect(purchase).not.toContain('AND NOT (');
  });

  it('the six former read-tail-sql consumers fetch native fragments and the TS file is retired', () => {
    expect(existsSync(resolve(adapters, 'read-tail-sql.ts'))).toBe(false);
    const readPolicy = src('work-social-read-policy.ts');
    expect(readPolicy).toContain("'social_purchase_actor_exists_head'");
    expect(readPolicy).toContain("'social_purchase_actor_cte_head'");
    expect(readPolicy).toContain("'social_purchase_actor_cte_now_where'");
    expect(readPolicy).toContain("'social_purchase_actor_cte_unselected_head'");
    expect(readPolicy).toContain("'project_purchase_source_absent_wrap_head'");
    expect(readPolicy).toContain("'workforce_actor_scope_exists_head'");
    expect(readPolicy).toContain("'project_purchase_source_absent_head'");
    expect(readPolicy).not.toContain('read-tail-sql');
    const purchases = src('work-social-purchases.ts');
    expect(purchases).toContain("'social_purchase_actor_cte_head'");
    expect(purchases).toContain("'social_purchase_actor_cte_close'");
    expect(purchases).toContain("'social_purchase_actor_feature_head'");
    expect(purchases).not.toContain('read-tail-sql');
    const attach = src('messaging-attachment-purchases.ts');
    expect(attach).toContain("'workforce_actor_scope_exists_head'");
    expect(attach).not.toContain('read-tail-sql');
    const workSource = src('work-social-source.ts');
    expect(workSource).toContain("'social_pms_source_fact_exists_head'");
    expect(workSource).not.toContain('./read-tail-sql');
    const policy = src('social-source-policy.ts');
    expect(policy).toContain("'social_post_source_pms_guard_head'");
    expect(policy).toContain("'social_post_source_pms_guard_mid'");
    expect(policy).not.toContain('read-tail-sql');
    const taskPolicy = src('work-task-read-policy.ts');
    expect(taskPolicy).toContain("'social_task_origin_guard_head'");
    expect(taskPolicy).toContain("'social_purchase_actor_feature_head'");
    expect(taskPolicy).not.toContain('read-tail-sql');
    const purchase = src('work-task-purchase-source.ts');
    expect(purchase).toContain("nativeInboxSqlFragment('system','work_task_social_purchase_predicate_head')");
    expect(purchase).not.toContain('read-tail-sql');
    expect(purchase).not.toContain('socialTaskOriginGuard');
  });
});
