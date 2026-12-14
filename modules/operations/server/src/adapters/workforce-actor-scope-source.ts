import 'server-only';
import {packageClockSql,nativeCommercialCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import {scheduledFeaturePredicate} from '@erpx/pms-server/public/feature-availability';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import type {StaffActor} from '@erpx/operations-server/domain/staff-policy';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOperationsGuard,nativeOperationsReadFirst} from './native-operations-read';
import {nativeOperationsFragment,OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_BOTH_EMPTY,OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_DEFAULT,OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_FROM_EMPTY,OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_TABLE_EMPTY,OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_BOUND,OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_BOUND_CLOCK,OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_HANDBOOK,OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_WORKSPACE_CLOCK,OPERATIONS_FRAGMENT_WORKFORCE_PURCHASED_CLOCK_BOUND_HEAD,OPERATIONS_FRAGMENT_WORKFORCE_PURCHASED_CLOCK_WORKSPACE_HEAD,OPERATIONS_FRAGMENT_WORKFORCE_TASK_SCOPE} from './native-operations-plan';
/** Viewer-clock CTE/head rendering is Rust-owned (kind
 *  operations_rd_work_projection_viewer_clock_head); no TS twin remains. */
/** Canonical task scope projection shared by Operations owner reads, planned
 *  by the native caller-unit fragment contract. */
export const OPERATIONS_TASK_SCOPE_SQL = nativeOperationsFragment(OPERATIONS_FRAGMENT_WORKFORCE_TASK_SCOPE);

/** Closed current-workforce scope witness kinds keyed by the scope helper's
 *  bind count: base, authority, HR appointment, or both. */
const WORKFORCE_ACTOR_SCOPE_KINDS = new Map<number,string>([
  [16, 'operations_rd_workforce_actor_scope_base'],
  [22, 'operations_rd_workforce_actor_scope_authority'],
  [20, 'operations_rd_workforce_actor_scope_hr'],
  [26, 'operations_rd_workforce_actor_scope_authority_hr'],
]);

/** Evaluate the current original workforce scope through the native owner plan
 *  on the caller's open unit. The authority/HR shape is closed and enumerated;
 *  an unexpected scope fails closed instead of composing caller SQL. */
export async function nativeWorkforceActorScopeExists(database:SqlDatabase,actor:StaffActor):Promise<boolean>{
  const scope=await currentAssignmentReadScope(actor,'workforce_actor_scope'),kind=WORKFORCE_ACTOR_SCOPE_KINDS.get(scope.args.length);
  if(!kind)throw new ApiError(503,'OPERATIONS_NATIVE_PLAN_UNAVAILABLE','The native Operations plan is unavailable.');
  return !!(await nativeOperationsReadFirst(kind,[actor.companyId,actor.branchId,actor.departmentId,...scope.args],database));
}

const WORKFORCE_ACTOR_SCOPE_FEATURE_KINDS = new Map<number,string>([
  [16, 'operations_rd_workforce_actor_scope_feature_base'],
  [22, 'operations_rd_workforce_actor_scope_feature_authority'],
  [20, 'operations_rd_workforce_actor_scope_feature_hr'],
  [26, 'operations_rd_workforce_actor_scope_feature_authority_hr'],
]);

/** Evaluate the current workforce scope with the fixed Operations feature
 *  predicate, matching the original Work task readiness probe. */
export async function nativeWorkforceActorScopeFeatureExists(database:SqlDatabase,actor:StaffActor):Promise<boolean>{
  const scope=await currentAssignmentReadScope(actor,'workforce_actor_scope'),kind=WORKFORCE_ACTOR_SCOPE_FEATURE_KINDS.get(scope.args.length);
  if(!kind)throw new ApiError(503,'OPERATIONS_NATIVE_PLAN_UNAVAILABLE','The native Operations plan is unavailable.');
  return !!(await nativeOperationsReadFirst(kind,[actor.companyId,actor.branchId,actor.departmentId,...scope.args],database));
}

const WORKFORCE_ACTOR_SCOPE_GUARD_KINDS = new Map<number,string>([
  [16, 'operations_rd_guard_workforce_actor_scope_base'],
  [22, 'operations_rd_guard_workforce_actor_scope_authority'],
  [20, 'operations_rd_guard_workforce_actor_scope_hr'],
  [26, 'operations_rd_guard_workforce_actor_scope_authority_hr'],
]);

/** Prepare the closed current-workforce guard (with the Operations feature
 *  predicate) for the caller's assertion writer. Callers await the
 *  descriptor planned on their open unit. */
export async function nativeWorkforceActorScopeGuard(database:SqlDatabase,key:string,step:string,actor:StaffActor){
  const scope=await currentAssignmentReadScope(actor,'workforce_actor_scope'),kind=WORKFORCE_ACTOR_SCOPE_GUARD_KINDS.get(scope.args.length);
  if(!kind)throw new ApiError(503,'OPERATIONS_NATIVE_PLAN_UNAVAILABLE','The native Operations plan is unavailable.');
  return nativeOperationsGuard(database,key,step,kind,[actor.companyId,actor.branchId,actor.departmentId,...scope.args]);
}
const unavailable = (): never => {
  throw new ApiError(503, 'OPERATIONS_NATIVE_PLAN_UNAVAILABLE', 'The native Operations plan is unavailable.');
};

/** Canonical actor-scope input projection, planned by the native
 *  caller-unit fragment contract. The segment set is closed to the exact
 *  tuples production and registered callers render (handbook, bound, and
 *  the two clock inputs); every other tuple fails closed instead of
 *  composing caller segments. */
const WORKFORCE_ACTOR_SCOPE_INPUT_KINDS = new Map<string, string>([
  [JSON.stringify(['a.company_id', '?::text branch_id', '?::text department_id', '']), OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_HANDBOOK],
  [JSON.stringify(['?::text company_id', '?::text branch_id', '?::text department_id', '']), OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_BOUND],
  [JSON.stringify(['workspace_records.company_id company_id', 'workspace_records.branch_id', 'workspace_records.department_id', `,${packageClockSql} now_ms`]), OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_WORKSPACE_CLOCK],
  [JSON.stringify(['?::text company_id', '?::text branch_id', '?::text department_id', `,${packageClockSql} now_ms`]), OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_BOUND_CLOCK],
]);
export const operationsActorScopeInput = (company: string, branch: string, department: string, clock = '') => {
  const kind = WORKFORCE_ACTOR_SCOPE_INPUT_KINDS.get(JSON.stringify([company, branch, department, clock]));
  if (!kind) return unavailable();
  return nativeOperationsFragment(kind);
};
/** Canonical bound actor-scope existence clause preserving original spacing,
 *  planned by the native caller-unit fragment contract. The FROM and table
 *  separators form a closed set of the four spacing variants callers
 *  render; every other separator pair fails closed. */
export const operationsActorScopeInputExists = (where: string, fromSep = ' ', tableSep = ' ') => {
  const kind =
    fromSep === ' ' && tableSep === ' ' ? OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_DEFAULT
    : fromSep === '' && tableSep === ' ' ? OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_FROM_EMPTY
    : fromSep === ' ' && tableSep === '' ? OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_TABLE_EMPTY
    : fromSep === '' && tableSep === '' ? OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_BOTH_EMPTY
    : unavailable();
  return `${nativeOperationsFragment(kind)}${where}`;
};
/** Canonical purchased Work actor-scope clock probe shared by the two record
 *  workspace guards. The fixed head is planned by the native caller-unit
 *  fragment contract for the two closed segment tuples (workspace records
 *  and bound input); the scope predicate and the purchased-history and
 *  feature clauses stay caller-computed. Every other tuple fails closed. */
export const operationsPurchasedActorScopeClockExists = async (company: string, branch: string, department: string, where: string) => {
  const kind =
    company === 'workspace_records.company_id company_id' && branch === 'workspace_records.branch_id' && department === 'workspace_records.department_id' ? OPERATIONS_FRAGMENT_WORKFORCE_PURCHASED_CLOCK_WORKSPACE_HEAD
    : company === '?::text company_id' && branch === '?::text branch_id' && department === '?::text department_id' ? OPERATIONS_FRAGMENT_WORKFORCE_PURCHASED_CLOCK_BOUND_HEAD
    : unavailable();
  return `${nativeOperationsFragment(kind)}${where} AND ${await nativeCommercialCapabilityPredicate('workforce_actor_scope.company_id', 'work.actions', 'history', 'workforce_actor_scope.now_ms')} AND ${scheduledFeaturePredicate('workforce_actor_scope.company_id', 'operations')})`;
};
