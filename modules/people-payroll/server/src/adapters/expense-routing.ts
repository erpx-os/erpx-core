import { PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL } from './pp-read-tail-r19-sources';
import { createExpenseRoute, createLegacyExpenseRoute, createSpendingUsers, createExpensePoolCandidates, createSpendingStepCandidates, type ExpenseIdentityActor, type ExpenseRoutePlan, type ExpenseRoutingPorts } from "@erpx/people-payroll-server/application/expense-routing";
/** Native Expense adapter; preserves legacy persistence and command semantics. */
import {policyRead} from "@erpx/identity-access-server/public/iam-read-snapshot";
import {nativePpGuard} from './native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {personIdentityIds} from "@erpx/identity-access-server/public/iam-person";
import { reportingRosterFacts, activeDepartmentFact } from "@erpx/organization-server/public/profile-facts";
import { workflowStaffRoleUsers } from "@erpx/identity-access-server/public/workflow-role-facts";
import { activeStaffLevelRanks } from "@erpx/operations-server/public/staff-facts";
import {spendingTemplate} from '@erpx/people-payroll-server/public/spending-template-read';
import type { SpendingKind } from "@erpx/platform-shared-ui/lib/spending";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {
  activeStaff,
  staffPeople,
  reportingChain,
  type ApprovalRoute,
  type RecordScope,
} from "@erpx/operations-server/public/staff-policy";
import type {ApprovalInstance,ApprovalStep} from '@erpx/workflow-server/public/approvals';

// Capture before eligibility reads, then compare inside the committing batch.
// This includes level/routing changes and additions as well as role revocations.

export async function expenseAuthoritySnapshot(
  db: SqlDatabase,
  companyId: string,
) {
  const args = Array(7).fill(companyId) as string[];
  const row = await policyRead(db, JSON.stringify(["expense-authority-snapshot",companyId]), () => nativePeoplePayrollReadAll<{ snapshot: string }>('people_payroll_rd_expense_authority_snapshot',args,db).then(result=>result.results[0]??null));
  return {
    snapshot: row!.snapshot,
    args: [...args, row!.snapshot],
    guard: (key: string, label = "expense-authority-snapshot") =>
      nativePpGuard("pp_guard_expense_authority_snapshot", key, label, [...args, row!.snapshot]),
  };
}

export async function expenseRoleUsers(db: SqlDatabase, scope: RecordScope, role: string | null) {
  return workflowStaffRoleUsers(db, scope, role);
}

/** Compose typed owner facts; SQL and concrete policy-error mapping stay native. */
function nativeExpenseRoutingPorts(db: SqlDatabase): ExpenseRoutingPorts {
  return {
    error: violation => new ApiError(violation.status, violation.code, violation.message),
    rejection: error => error instanceof ApiError ? error.message : null,
    authority: async companyId => ({ native: await expenseAuthoritySnapshot(db, companyId) }),
    staff: (companyId, userId) => activeStaff(db, companyId, userId),
    activeDepartment: (companyId, departmentId) => activeDepartmentFact(db, companyId, departmentId),
    levels: companyId => activeStaffLevelRanks(db, companyId),
    staffPeople: companyId => staffPeople(db, companyId),
    reportingChain,
    engagementGuard: staff => ({ native: { query: PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL, args: [staff.engagement_id, staff.engagement_version] } }),
    roleUsers: (scope, role) => expenseRoleUsers(db, scope, role),
    identities: (companyId, users, actor) => personIdentityIds(db, companyId, users, actor?.holdingId && actor.holdingSlug ? { holdingId: actor.holdingId, holdingSlug: actor.holdingSlug, companyId: actor.companyId, userId: actor.userId } : undefined),
    roster: companyId => reportingRosterFacts(db, companyId),
    today: () => new Date().toISOString().slice(0, 10),
    template: companyId => spendingTemplate(db, companyId),
    async department(companyId, userId, excluded) {
      const native = await (await import("@erpx/organization-server/public/department-authority-reads")).departmentRoute(db, companyId, userId, excluded);
      return { scope: native.scope, steps: native.steps, blockedReason: native.blockedReason ?? null, guards: native.checks?.map(check => ({ native: check })) };
    },
    departmentEligible: async (companyId, userId, snapshot) => (await import("@erpx/organization-server/public/department-authority-reads")).departmentStepEligible(db, companyId, userId, snapshot),
    spendingUsers: (scope, role) => spendingUsers(db, scope, role),
    claim: instance => nativePeoplePayrollReadAll<{ prepared_by: string; claimant_user_id: string; accounting_json: string }>('people_payroll_rd_expense_route_claim',[instance.record_id, instance.company_id],db).then(result=>result.results[0]??null),
  };
}
/** Map plan guards to typed route checks. Only a well-formed {query,args}
 * native becomes a check; downstream stages it through the workflow
 * routeCheckAssertion helper (kind wf_native_route_check_assertion), whose
 * Rust planner admits only its closed ROUTE_CHECK_CONDITIONS byte-for-byte
 * and fails closed on any other selector. This producer's closed conditions
 * are the engagement guard above (hr_engagements id/version/active) and the
 * department guards (department-flow version, engagement by Company); a
 * non-closed {query,args} is kept here and still fails closed downstream.
 * The authority-snapshot guard native ({snapshot,args,guard}) carries no
 * query and is NOT a route check: it must not be mapped into checks. It
 * previously staged a non-string selector that the planner always rejects,
 * failing such commits closed accidentally regardless of snapshot state.
 * Snapshot enforcement remains the guard's own .guard(key) statement staged
 * by workflow and expense commands, never a route check. */
export function expenseRouteChecks(guards: ExpenseRoutePlan["guards"]): NonNullable<ApprovalRoute["checks"]> {
  const checks: NonNullable<ApprovalRoute["checks"]> = [];
  for (const guard of guards ?? []) {
    const native = guard.native;
    if (native !== null && typeof native === "object" && "query" in native && typeof native.query === "string" && native.query.length > 0 && "args" in native && Array.isArray(native.args))
      checks.push({ query: native.query, args: [...native.args] as (string | number | null)[] });
  }
  return checks;
}
function nativeExpenseRoute(plan: ExpenseRoutePlan): ApprovalRoute {
  return { scope: plan.scope, steps: plan.steps, blockedReason: plan.blockedReason, ...(plan.guards === undefined ? {} : { checks: expenseRouteChecks(plan.guards) }) };
}
export async function legacyExpenseRoute(db: SqlDatabase, companyId: string, userId: string, excluded: string[] = [], departmentOnly = false): Promise<ApprovalRoute> {
  return nativeExpenseRoute(await createLegacyExpenseRoute(nativeExpenseRoutingPorts(db))(companyId, userId, excluded, departmentOnly));
}
export async function expensePoolCandidates(db: SqlDatabase, instance: ApprovalInstance, step: ApprovalStep, steps: ApprovalStep[], actor?: ExpenseIdentityActor) {
  return createExpensePoolCandidates(nativeExpenseRoutingPorts(db))(instance, step, steps, actor);
}
/** Employee resource requests reuse department eligibility, without expense finance stages. */
export function resourceRequestRoute(db: SqlDatabase, companyId: string, requester: string, preparer: string) {
  return legacyExpenseRoute(db, companyId, requester, [preparer], true);
}
/** Preserve the operation snapshot cache around the injected profile policy. */
export async function spendingUsers(db: SqlDatabase, scope: RecordScope, role: string | null) {
  return (await policyRead(db, JSON.stringify(["spending-users", scope.company_id, scope.branch_id, scope.department_id, role]), () => createSpendingUsers(nativeExpenseRoutingPorts(db))(scope, role))).slice();
}
export async function expenseRoute(db: SqlDatabase, companyId: string, userId: string, excluded: string[] = [], departmentOnly = false, kind: SpendingKind = "expense"): Promise<ApprovalRoute> {
  return nativeExpenseRoute(await createExpenseRoute(nativeExpenseRoutingPorts(db))(companyId, userId, excluded, departmentOnly, kind));
}
/** Revalidate saved participants; never resolve a new reporting chain behind an existing decision. */
export async function spendingStepCandidates(db: SqlDatabase, scope: RecordScope, requester: string, preparers: string[], step: { stage?: string; requiredRole?: string; candidateUserIds?: string[]; snapshot?: Record<string, unknown> }, decisions: string[], actor?: ExpenseIdentityActor) {
  return createSpendingStepCandidates(nativeExpenseRoutingPorts(db))(scope, requester, preparers, step, decisions, actor);
}
