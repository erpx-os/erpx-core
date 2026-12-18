import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {nativeWorkflowWrite} from './native-workflow-write';
const WORK_CONTEXT_CONDITION = 'EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)';
const ASSIGNMENT_VERSION_CONDITION = 'EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=? AND a.user_id=? AND a.role=? AND a.company_id=?\n' +
  '         AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n' +
  "         AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?))\n" +
  '         AND EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status=\'active\')\n' +
  '         AND (a.scope_kind=\'holding\' OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status=\'active\'\n' +
  '           AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status=\'active\')))))';
const ROUTE_CHECK_CONDITIONS: readonly string[] = [
  'EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND version=?)',
  'EXISTS(SELECT 1 FROM (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status=\'active\')',
  'EXISTS(SELECT 1 FROM (SELECT "department_id","company_id","person_id","version","updated_by","updated_at" FROM department_heads) h JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n ON n.id=h.department_id WHERE h.department_id=? AND h.company_id=? AND h.version=? AND n.status=\'active\')',
  'EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status=\'active\')',
];
const ASSERTION_CONDITIONS: Readonly<Record<string, string>> = {
  'route-check.department-policy-version': ROUTE_CHECK_CONDITIONS[0],
  'route-check.staff-engagement-version-company-active': ROUTE_CHECK_CONDITIONS[1],
  'route-check.department-head': ROUTE_CHECK_CONDITIONS[2],
  'route-check.staff-engagement-version-active': ROUTE_CHECK_CONDITIONS[3],
  'override-independent': 'NOT iam_same_person(?, ?, ?) AND (?::text IS NULL OR NOT iam_same_person(?, ?, ?)) AND NOT EXISTS(SELECT 1 FROM approval_steps s WHERE s.instance_id=? AND s.ordinal<? AND s.state=\'approved\' AND iam_same_person(s.approver_user_id,?,?))',
  'asset-attachment-owner-version': 'EXISTS(SELECT 1 FROM operational_assets WHERE id=? AND company_id=? AND version=?)',
  'work-context': WORK_CONTEXT_CONDITION,
  'assignment-version': ASSIGNMENT_VERSION_CONDITION,
  'sales-price-list-active': 'EXISTS(SELECT 1 FROM sales_price_lists WHERE id=? AND company_id=? AND version=? AND status=\'active\' AND valid_from<=? AND valid_until>=?)',
};
function assertionIdentifier(condition: string): string {
  if (Object.prototype.hasOwnProperty.call(ASSERTION_CONDITIONS, condition)) return condition;
  const identifier = Object.keys(ASSERTION_CONDITIONS).find(key => ASSERTION_CONDITIONS[key] === condition);
  if (!identifier) throw new ApiError(422, 'WORKFLOW_COMMAND_ASSERTION_UNKNOWN', 'Review the Workflow owner guard request.');
  return identifier;
}
function plannedCondition(sql: string): string {
  const prefix = 'INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (';
  const suffix = ') THEN 1 ELSE 0 END)';
  if (sql.startsWith(prefix) && sql.endsWith(suffix)) return sql.slice(prefix.length, sql.length - suffix.length);
  return sql;
}
export function assertion(db:SqlDatabase,id:string,step:string,query:string,args:(string|number|null)[]=[]){return nativeWorkflowWrite('wf_native_command_assertions_3', [id,step,...args, assertionIdentifier(query)]);}
/** Stage one approval-route snapshot check through the native route-check
 * kind. The Rust planner admits only its closed owner conditions and renders
 * from its own copy; an unknown producer check fails closed there. */
export function routeCheckAssertion(db:SqlDatabase,id:string,step:string,check:{query:string;args:(string|number|null)[]}={query:'',args:[]}){return nativeWorkflowWrite('wf_native_route_check_assertion', [id,step,...(check.args ?? []), check.query]);}
/** Package an owner-planned caller-unit guard for the native assertion writer. */
export function assertionPlan(db:SqlDatabase,id:string,step:string,plan:{sql:string;values:readonly unknown[]}){return nativeWorkflowWrite('wf_native_command_assertions_3', [id,step,...plan.values, assertionIdentifier(plannedCondition(plan.sql))]);}
