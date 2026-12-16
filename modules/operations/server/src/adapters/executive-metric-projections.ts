import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {workTaskProjectionReadScope,workMetricHistoryAccess} from "@erpx/operations-server/adapters/record-purchases";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {executeNativeAll} from '@erpx/platform-runtime-server/public/native-plan';
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import {nativeOperationsReadSql,nativeOperationsFragmentReadSql} from './native-operations-read';
import {engineeringVerificationContext} from '@erpx/platform-administration-server/public/engineering-verification';
import { appsPackageEnforcementMode, pmsPackageEnforcementMode, projectsPackageEnforcementMode } from '@erpx/commercial-server/adapters/development-package-enforcement';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { operationsMetrics, operationsTaskCohort, operationsTaskVisibility, type OperationsMetricId } from '@erpx/platform-runtime-server/public/executive/operations-access';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
/** Native executive-metric read kinds (141 registered statements in
 * `native_operations_read_sql.rs`: 92 flat statements plus 49 fragment
 * templates below; every Rust exec-metric kind is referenced
 * here and every referenced kind is registered). Dispatch is exact: a
 * kind is selected only when the registered statement is byte-identical
 * to the retired TypeScript-composed SQL — the purchase/routine scope
 * fragment is the literal `TRUE` with no binds, an assignment is
 * selected (task-visibility shape).
 * The age-band label is the one time-varying shape: its kinds carry the
 * single captured `now` as the first three binds (bucket offsets stay SQL
 * literals), so dispatch is exact there too. Every other shape selects
 * an enforced flat kind or a fragment template below, or fails closed
 * on the empty kind — no TypeScript-composed SQL remains. */
const OPERATIONS_RD_EXEC_METRIC_MY_TASKS = 'operations_rd_exec_metric_my_tasks';
const OPERATIONS_RD_EXEC_METRIC_ROUTINES = 'operations_rd_exec_metric_routines';
const EXEC_METRIC_EXCEPTION_RESOLUTION_TIME_KINDS: Record<string, string> = {
    month_bscope: 'operations_rd_exec_metric_exception_resolution_time_month_bscope',
    month_dscope: 'operations_rd_exec_metric_exception_resolution_time_month_dscope',
    default_bscope: 'operations_rd_exec_metric_exception_resolution_time_default_bscope',
    default_dscope: 'operations_rd_exec_metric_exception_resolution_time_default_dscope',
};
/** Assignment-absent TRUE-purchase flat counterparts (4 kinds): the
 *  assignment-absent TRUE shapes, which flat dispatch cannot serve (it
 *  requires an assignment) and the fragment gate rejects (TRUE).
 *  Selected by the same assignment-presence predicate the fragment gate uses. */
const EXEC_METRIC_EXCEPTION_RESOLUTION_TIME_NA_KINDS: Record<string, string> = {
    month_bscope: 'operations_rd_exec_metric_exception_resolution_time_month_bscope_na',
    month_dscope: 'operations_rd_exec_metric_exception_resolution_time_month_dscope_na',
    default_bscope: 'operations_rd_exec_metric_exception_resolution_time_default_bscope_na',
    default_dscope: 'operations_rd_exec_metric_exception_resolution_time_default_dscope_na',
};
const EXEC_METRIC_OPEN_OPERATIONS_EXCEPTIONS_KINDS: Record<string, string> = {
    status_bscope: 'operations_rd_exec_metric_open_operations_exceptions_status_bscope',
    status_dscope: 'operations_rd_exec_metric_open_operations_exceptions_status_dscope',
    branch_bscope: 'operations_rd_exec_metric_open_operations_exceptions_branch_bscope',
    branch_dscope: 'operations_rd_exec_metric_open_operations_exceptions_branch_dscope',
    department_bscope: 'operations_rd_exec_metric_open_operations_exceptions_department_bscope',
    department_dscope: 'operations_rd_exec_metric_open_operations_exceptions_department_dscope',
    default_bscope: 'operations_rd_exec_metric_open_operations_exceptions_default_bscope',
    default_dscope: 'operations_rd_exec_metric_open_operations_exceptions_default_dscope',
    age_band_bscope: 'operations_rd_exec_metric_open_operations_exceptions_age_band_bscope',
    age_band_dscope: 'operations_rd_exec_metric_open_operations_exceptions_age_band_dscope',
};
const EXEC_METRIC_OPERATIONS_ESCALATIONS_KINDS: Record<string, string> = {
    status_bscope: 'operations_rd_exec_metric_operations_escalations_status_bscope',
    status_dscope: 'operations_rd_exec_metric_operations_escalations_status_dscope',
    branch_bscope: 'operations_rd_exec_metric_operations_escalations_branch_bscope',
    branch_dscope: 'operations_rd_exec_metric_operations_escalations_branch_dscope',
    department_bscope: 'operations_rd_exec_metric_operations_escalations_department_bscope',
    department_dscope: 'operations_rd_exec_metric_operations_escalations_department_dscope',
    default_bscope: 'operations_rd_exec_metric_operations_escalations_default_bscope',
    default_dscope: 'operations_rd_exec_metric_operations_escalations_default_dscope',
    age_band_bscope: 'operations_rd_exec_metric_operations_escalations_age_band_bscope',
    age_band_dscope: 'operations_rd_exec_metric_operations_escalations_age_band_dscope',
};
/** Assignment-absent TRUE-purchase flat counterparts (20 kinds): the
 *  assignment-absent TRUE shapes, which flat dispatch cannot serve (it
 *  requires an assignment) and the fragment gate rejects (TRUE).
 *  Selected by the same assignment-presence predicate the fragment gate uses. */
const EXEC_METRIC_OPEN_NA_KINDS: Record<string, string> = {
    status_bscope: 'operations_rd_exec_metric_open_operations_exceptions_status_bscope_na',
    status_dscope: 'operations_rd_exec_metric_open_operations_exceptions_status_dscope_na',
    branch_bscope: 'operations_rd_exec_metric_open_operations_exceptions_branch_bscope_na',
    branch_dscope: 'operations_rd_exec_metric_open_operations_exceptions_branch_dscope_na',
    department_bscope: 'operations_rd_exec_metric_open_operations_exceptions_department_bscope_na',
    department_dscope: 'operations_rd_exec_metric_open_operations_exceptions_department_dscope_na',
    default_bscope: 'operations_rd_exec_metric_open_operations_exceptions_default_bscope_na',
    default_dscope: 'operations_rd_exec_metric_open_operations_exceptions_default_dscope_na',
    age_band_bscope: 'operations_rd_exec_metric_open_operations_exceptions_age_band_bscope_na',
    age_band_dscope: 'operations_rd_exec_metric_open_operations_exceptions_age_band_dscope_na',
};
const EXEC_METRIC_ESCALATIONS_NA_KINDS: Record<string, string> = {
    status_bscope: 'operations_rd_exec_metric_operations_escalations_status_bscope_na',
    status_dscope: 'operations_rd_exec_metric_operations_escalations_status_dscope_na',
    branch_bscope: 'operations_rd_exec_metric_operations_escalations_branch_bscope_na',
    branch_dscope: 'operations_rd_exec_metric_operations_escalations_branch_dscope_na',
    department_bscope: 'operations_rd_exec_metric_operations_escalations_department_bscope_na',
    department_dscope: 'operations_rd_exec_metric_operations_escalations_department_dscope_na',
    default_bscope: 'operations_rd_exec_metric_operations_escalations_default_bscope_na',
    default_dscope: 'operations_rd_exec_metric_operations_escalations_default_dscope_na',
    age_band_bscope: 'operations_rd_exec_metric_operations_escalations_age_band_bscope_na',
    age_band_dscope: 'operations_rd_exec_metric_operations_escalations_age_band_dscope_na',
};
/** Enforced-shape subset (42 census statements: my-tasks 9 purchase classes x
 *  auth/auth_hr, routines 3 classes x auth/auth_hr/base/hr + 12 prod-unbuilt).
 *  Dispatch is exact, mirroring the record-purchases probes: the arg count
 *  selects the shape (auth 24/53/82/107, auth+HR 28/61/94/123; routines
 *  base 21/22, HR 25/26, auth 27/28, auth+HR 31/32) and the enforced flags
 *  select the class (shadow renders identically to disabled except the two
 *  named shadow classes). My-tasks: only assignment-present selected web
 *  shapes are eligible — the social actor scope in the purchase fragment
 *  changes text for unselected actors. Routines: the routine scope text
 *  depends only on the arg-count shape, enforced flags and scheduled form
 *  (never on assignment presence), so every actor shape dispatches to its
 *  closed kind outside production or in the prod-unbuilt rollout form
 *  (unbuilt artifact, eng-FALSE arms); built/engineering forms and
 *  mode/arg-count mismatches fail closed on the empty kind (no routines
 *  fragment template remains). Binds/order unchanged. */
const EXEC_METRIC_MY_TASKS_ENFORCED_KINDS: Record<string, string> = {
    wnot_p0_m0_auth: 'operations_rd_exec_metric_my_tasks_wnot_p0_m0_auth',
    wnot_p0_m0_auth_hr: 'operations_rd_exec_metric_my_tasks_wnot_p0_m0_auth_hr',
    wdis_pshadow_m1_auth: 'operations_rd_exec_metric_my_tasks_wdis_pshadow_m1_auth',
    wdis_pshadow_m1_auth_hr: 'operations_rd_exec_metric_my_tasks_wdis_pshadow_m1_auth_hr',
    wnot_p1_m0_auth: 'operations_rd_exec_metric_my_tasks_wnot_p1_m0_auth',
    wnot_p1_m0_auth_hr: 'operations_rd_exec_metric_my_tasks_wnot_p1_m0_auth_hr',
    wnot_p1_m1_auth: 'operations_rd_exec_metric_my_tasks_wnot_p1_m1_auth',
    wnot_p1_m1_auth_hr: 'operations_rd_exec_metric_my_tasks_wnot_p1_m1_auth_hr',
    wshadow_p0_m1_auth: 'operations_rd_exec_metric_my_tasks_wshadow_p0_m1_auth',
    wshadow_p0_m1_auth_hr: 'operations_rd_exec_metric_my_tasks_wshadow_p0_m1_auth_hr',
    wenf_p0_m0_auth: 'operations_rd_exec_metric_my_tasks_wenf_p0_m0_auth',
    wenf_p0_m0_auth_hr: 'operations_rd_exec_metric_my_tasks_wenf_p0_m0_auth_hr',
    wenf_p0_m1_auth: 'operations_rd_exec_metric_my_tasks_wenf_p0_m1_auth',
    wenf_p0_m1_auth_hr: 'operations_rd_exec_metric_my_tasks_wenf_p0_m1_auth_hr',
    wenf_p1_m0_auth: 'operations_rd_exec_metric_my_tasks_wenf_p1_m0_auth',
    wenf_p1_m0_auth_hr: 'operations_rd_exec_metric_my_tasks_wenf_p1_m0_auth_hr',
    wenf_p1_m1_auth: 'operations_rd_exec_metric_my_tasks_wenf_p1_m1_auth',
    wenf_p1_m1_auth_hr: 'operations_rd_exec_metric_my_tasks_wenf_p1_m1_auth_hr',
};
const EXEC_METRIC_ROUTINES_ENFORCED_KINDS: Record<string, string> = {
    wenf_auth: 'operations_rd_exec_metric_routines_wenf_auth',
    wenf_auth_hr: 'operations_rd_exec_metric_routines_wenf_auth_hr',
    penf_auth: 'operations_rd_exec_metric_routines_penf_auth',
    penf_auth_hr: 'operations_rd_exec_metric_routines_penf_auth_hr',
    wenf_penf_auth: 'operations_rd_exec_metric_routines_wenf_penf_auth',
    wenf_penf_auth_hr: 'operations_rd_exec_metric_routines_wenf_penf_auth_hr',
    wenf_base: 'operations_rd_exec_metric_routines_wenf_base',
    wenf_hr: 'operations_rd_exec_metric_routines_wenf_hr',
    penf_base: 'operations_rd_exec_metric_routines_penf_base',
    penf_hr: 'operations_rd_exec_metric_routines_penf_hr',
    wenf_penf_base: 'operations_rd_exec_metric_routines_wenf_penf_base',
    wenf_penf_hr: 'operations_rd_exec_metric_routines_wenf_penf_hr',
    wenf_auth_prod_unbuilt: 'operations_rd_exec_metric_routines_wenf_auth_prod_unbuilt',
    wenf_auth_hr_prod_unbuilt: 'operations_rd_exec_metric_routines_wenf_auth_hr_prod_unbuilt',
    wenf_base_prod_unbuilt: 'operations_rd_exec_metric_routines_wenf_base_prod_unbuilt',
    wenf_hr_prod_unbuilt: 'operations_rd_exec_metric_routines_wenf_hr_prod_unbuilt',
    penf_auth_prod_unbuilt: 'operations_rd_exec_metric_routines_penf_auth_prod_unbuilt',
    penf_auth_hr_prod_unbuilt: 'operations_rd_exec_metric_routines_penf_auth_hr_prod_unbuilt',
    penf_base_prod_unbuilt: 'operations_rd_exec_metric_routines_penf_base_prod_unbuilt',
    penf_hr_prod_unbuilt: 'operations_rd_exec_metric_routines_penf_hr_prod_unbuilt',
    wenf_penf_auth_prod_unbuilt: 'operations_rd_exec_metric_routines_wenf_penf_auth_prod_unbuilt',
    wenf_penf_auth_hr_prod_unbuilt: 'operations_rd_exec_metric_routines_wenf_penf_auth_hr_prod_unbuilt',
    wenf_penf_base_prod_unbuilt: 'operations_rd_exec_metric_routines_wenf_penf_base_prod_unbuilt',
    wenf_penf_hr_prod_unbuilt: 'operations_rd_exec_metric_routines_wenf_penf_hr_prod_unbuilt',
};
/** Single-template fragment kind for the my-tasks count site: every
 *  non-TRUE purchase shape not selected by the flat enforced dispatch
 *  splices its already-rendered scope fragment into the fixed template
 *  (census-verified byte-identical across dev/prod/eng forms). Routines
 *  have no fragment template: closed enforced kinds or fail-closed. */
const EXEC_METRIC_MY_TASKS_FRAGMENT_KINDS: Record<string, string> = { frag: 'operations_rd_exec_metric_my_tasks_frag' };
const selectedWebActor = (a: WorkContext) => typeof a.assignmentId === 'string' && a.assignmentId.length > 0 && typeof a.role === 'string' && 'branchId' in a && 'departmentId' in a;
const scheduledFormPresent = (where: string) => where.includes('company_feature_rollouts') || where.includes('engineering_subject');
async function myTasksEnforcedKind(a: WorkContext, purchase: { where: string; args: unknown[] }) {
    if (process.env.NODE_ENV === 'production' || !selectedWebActor(a) || scheduledFormPresent(purchase.where)) return '';
    const n = purchase.args.length;
    if (![24, 28, 53, 61, 82, 94, 107, 123].includes(n)) return '';
    const [mode, projectMode] = await Promise.all([appsPackageEnforcementMode(), projectsPackageEnforcementMode()]);
    const mEnf = await pmsPackageEnforcementMode() === 'enforced', pEnf = projectMode === 'enforced', hr = [28, 61, 94, 123].includes(n);
    const key = mode !== 'enforced' && !pEnf && !mEnf && (n === 24 || n === 28) ? 'wnot_p0_m0'
        : mode === 'disabled' && projectMode === 'shadow' && mEnf && (n === 53 || n === 61) ? 'wdis_pshadow_m1'
        : mode !== 'enforced' && pEnf && !mEnf && (n === 82 || n === 94) ? 'wnot_p1_m0'
        : mode !== 'enforced' && pEnf && mEnf && (n === 82 || n === 94) ? 'wnot_p1_m1'
        : mode === 'shadow' && !pEnf && mEnf && (n === 82 || n === 94) ? 'wshadow_p0_m1'
        : mode === 'enforced' && !pEnf && !mEnf && (n === 107 || n === 123) ? 'wenf_p0_m0'
        : mode === 'enforced' && !pEnf && mEnf && (n === 107 || n === 123) ? 'wenf_p0_m1'
        : mode === 'enforced' && pEnf && !mEnf && (n === 107 || n === 123) ? 'wenf_p1_m0'
        : mode === 'enforced' && pEnf && mEnf && (n === 107 || n === 123) ? 'wenf_p1_m1' : '';
    return key ? EXEC_METRIC_MY_TASKS_ENFORCED_KINDS[`${key}_${hr ? 'auth_hr' : 'auth'}`] ?? '' : '';
}
async function routinesEnforcedKind(routineArgs: readonly unknown[]) {
    const prodUnbuilt = process.env.NODE_ENV === 'production';
    const n = routineArgs.length;
    if (![21, 22, 25, 26, 27, 28, 31, 32].includes(n)) return '';
    const [mode, projectMode] = await Promise.all([appsPackageEnforcementMode(), projectsPackageEnforcementMode()]);
    const shape = n === 21 || n === 22 ? 'base' : n === 25 || n === 26 ? 'hr' : n === 31 || n === 32 ? 'auth_hr' : 'auth';
    const key = mode === 'enforced' && projectMode !== 'enforced' && [21, 25, 27, 31].includes(n) ? 'wenf'
        : mode !== 'enforced' && projectMode === 'enforced' && [22, 26, 28, 32].includes(n) ? 'penf'
        : mode === 'enforced' && projectMode === 'enforced' && [22, 26, 28, 32].includes(n) ? 'wenf_penf' : '';
    return key ? EXEC_METRIC_ROUTINES_ENFORCED_KINDS[`${key}_${shape}${prodUnbuilt ? '_prod_unbuilt' : ''}`] ?? '' : '';
}
/** Fragment kinds (24 assignment-present templates + 24 assignment-absent
 *  NA templates: exception 4+4, open 10+10, escalations 10+10 — the extra
 *  pair per metric/visibility is the age-band label). The Rust owner
 *  holds every fixed byte of each site template; the already rendered
 *  purchase.where fragment is spliced at the marker under the
 *  empty/semicolon guards (bridge and planner both fail closed). A fragment
 *  kind is selected for any non-TRUE purchase shape whose fragment is safe
 *  (non-empty, no ';', placeholder count == purchase bind count — the
 *  resolver revalidates the total; an engineering_subject marker only under
 *  production with an eng context present, the rollout form admitted
 *  verbatim), the visibility template matching the actor's assignment
 *  presence (the social-post fence bind differs). This admits base/HR,
 *  social-unselected, assignment-absent, handover and production/
 *  eng-attested purchase shapes — the fragment passes verbatim, so assembly
 *  is byte-identical by construction (census-verified per class, prod/eng
 *  forms included). Template binds (visibility+cohort, preceded by the
 *  three captured-now binds for the age-band label) precede the fragment
 *  binds exactly as the retired builder composed them. */
const EXEC_METRIC_EXCEPTION_FRAGMENT_KINDS: Record<string, string> = {
    month_bscope: 'operations_rd_exec_metric_exception_resolution_time_month_bscope_frag',
    month_dscope: 'operations_rd_exec_metric_exception_resolution_time_month_dscope_frag',
    default_bscope: 'operations_rd_exec_metric_exception_resolution_time_default_bscope_frag',
    default_dscope: 'operations_rd_exec_metric_exception_resolution_time_default_dscope_frag',
};
const EXEC_METRIC_OPEN_FRAGMENT_KINDS: Record<string, string> = {
    status_bscope: 'operations_rd_exec_metric_open_operations_exceptions_status_bscope_frag',
    status_dscope: 'operations_rd_exec_metric_open_operations_exceptions_status_dscope_frag',
    branch_bscope: 'operations_rd_exec_metric_open_operations_exceptions_branch_bscope_frag',
    branch_dscope: 'operations_rd_exec_metric_open_operations_exceptions_branch_dscope_frag',
    department_bscope: 'operations_rd_exec_metric_open_operations_exceptions_department_bscope_frag',
    department_dscope: 'operations_rd_exec_metric_open_operations_exceptions_department_dscope_frag',
    default_bscope: 'operations_rd_exec_metric_open_operations_exceptions_default_bscope_frag',
    default_dscope: 'operations_rd_exec_metric_open_operations_exceptions_default_dscope_frag',
    age_band_bscope: 'operations_rd_exec_metric_open_operations_exceptions_age_band_bscope_frag',
    age_band_dscope: 'operations_rd_exec_metric_open_operations_exceptions_age_band_dscope_frag',
};
const EXEC_METRIC_ESCALATIONS_FRAGMENT_KINDS: Record<string, string> = {
    status_bscope: 'operations_rd_exec_metric_operations_escalations_status_bscope_frag',
    status_dscope: 'operations_rd_exec_metric_operations_escalations_status_dscope_frag',
    branch_bscope: 'operations_rd_exec_metric_operations_escalations_branch_bscope_frag',
    branch_dscope: 'operations_rd_exec_metric_operations_escalations_branch_dscope_frag',
    department_bscope: 'operations_rd_exec_metric_operations_escalations_department_bscope_frag',
    department_dscope: 'operations_rd_exec_metric_operations_escalations_department_dscope_frag',
    default_bscope: 'operations_rd_exec_metric_operations_escalations_default_bscope_frag',
    default_dscope: 'operations_rd_exec_metric_operations_escalations_default_dscope_frag',
    age_band_bscope: 'operations_rd_exec_metric_operations_escalations_age_band_bscope_frag',
    age_band_dscope: 'operations_rd_exec_metric_operations_escalations_age_band_dscope_frag',
};
const EXEC_METRIC_EXCEPTION_FRAGMENT_NA_KINDS: Record<string, string> = {
    month_bscope: 'operations_rd_exec_metric_exception_resolution_time_month_bscope_frag_na',
    month_dscope: 'operations_rd_exec_metric_exception_resolution_time_month_dscope_frag_na',
    default_bscope: 'operations_rd_exec_metric_exception_resolution_time_default_bscope_frag_na',
    default_dscope: 'operations_rd_exec_metric_exception_resolution_time_default_dscope_frag_na',
};
const EXEC_METRIC_OPEN_FRAGMENT_NA_KINDS: Record<string, string> = {
    status_bscope: 'operations_rd_exec_metric_open_operations_exceptions_status_bscope_frag_na',
    status_dscope: 'operations_rd_exec_metric_open_operations_exceptions_status_dscope_frag_na',
    branch_bscope: 'operations_rd_exec_metric_open_operations_exceptions_branch_bscope_frag_na',
    branch_dscope: 'operations_rd_exec_metric_open_operations_exceptions_branch_dscope_frag_na',
    department_bscope: 'operations_rd_exec_metric_open_operations_exceptions_department_bscope_frag_na',
    department_dscope: 'operations_rd_exec_metric_open_operations_exceptions_department_dscope_frag_na',
    default_bscope: 'operations_rd_exec_metric_open_operations_exceptions_default_bscope_frag_na',
    default_dscope: 'operations_rd_exec_metric_open_operations_exceptions_default_dscope_frag_na',
    age_band_bscope: 'operations_rd_exec_metric_open_operations_exceptions_age_band_bscope_frag_na',
    age_band_dscope: 'operations_rd_exec_metric_open_operations_exceptions_age_band_dscope_frag_na',
};
const EXEC_METRIC_ESCALATIONS_FRAGMENT_NA_KINDS: Record<string, string> = {
    status_bscope: 'operations_rd_exec_metric_operations_escalations_status_bscope_frag_na',
    status_dscope: 'operations_rd_exec_metric_operations_escalations_status_dscope_frag_na',
    branch_bscope: 'operations_rd_exec_metric_operations_escalations_branch_bscope_frag_na',
    branch_dscope: 'operations_rd_exec_metric_operations_escalations_branch_dscope_frag_na',
    department_bscope: 'operations_rd_exec_metric_operations_escalations_department_bscope_frag_na',
    department_dscope: 'operations_rd_exec_metric_operations_escalations_department_dscope_frag_na',
    default_bscope: 'operations_rd_exec_metric_operations_escalations_default_bscope_frag_na',
    default_dscope: 'operations_rd_exec_metric_operations_escalations_default_dscope_frag_na',
    age_band_bscope: 'operations_rd_exec_metric_operations_escalations_age_band_bscope_frag_na',
    age_band_dscope: 'operations_rd_exec_metric_operations_escalations_age_band_dscope_frag_na',
};
function purchaseFragmentKind(a: WorkContext, purchase: { where: string; args: unknown[] }, assignKinds: Record<string, string>, noassignKinds: Record<string, string>, key: string) {
    if (!purchase.where || purchase.where === 'TRUE' || purchase.where.includes(';')) return '';
    if (purchase.where.includes('engineering_subject') && !(process.env.NODE_ENV === 'production' && engineeringVerificationContext())) return '';
    if ((purchase.where.match(/\?/g) ?? []).length !== purchase.args.length) return '';
    return (a.assignmentId ? assignKinds : noassignKinds)[key] ?? '';
}
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const access=await workMetricHistoryAccess(sourceDb,a);if(access[id as keyof typeof access]===false)throw new ApiError(403,'METRIC_SOURCE_UNAVAILABLE','This Work metric requires its retained purchase and current original authority.');
    const purchase=await workTaskProjectionReadScope(sourceDb,a);
    const spec = specs[id], scopeArgs = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];
    let values: unknown[] = [], referenceAtOverride: number | null = null, kind = '', fragment = '';
    const purchaseTrue = purchase.where === 'TRUE' && purchase.args.length === 0;
    if (id === "my-tasks") {
        values = [...scopeArgs, a.userId, Date.parse(f.from), Date.parse(f.to) + 86400000,...purchase.args];
        if (purchaseTrue) kind = OPERATIONS_RD_EXEC_METRIC_MY_TASKS;
        else if ((kind = await myTasksEnforcedKind(a, purchase))) { /* enforced-shape kind above; values unchanged */ }
        else if (purchaseFragmentKind(a, purchase, EXEC_METRIC_MY_TASKS_FRAGMENT_KINDS, EXEC_METRIC_MY_TASKS_FRAGMENT_KINDS, 'frag')) { kind = 'operations_rd_exec_metric_my_tasks_frag'; fragment = purchase.where; }
    }
    if (operationsMetrics.includes(id as OperationsMetricId)) {
        const metric = id as OperationsMetricId, now = Date.now();
        referenceAtOverride = now;
        const visibility = await operationsTaskVisibility(a, now), cohort = operationsTaskCohort(metric, "t", a, f, now);
        values = [...visibility.values, ...cohort.values,...purchase.args];
        const visibilityScope = a.departmentId ? 'dscope' : 'bscope';
        if (metric === "exception-resolution-time") {
            if (purchaseTrue && a.assignmentId) kind = EXEC_METRIC_EXCEPTION_RESOLUTION_TIME_KINDS[`${breakdown === "month" ? "month" : "default"}_${visibilityScope}`];
            else if (purchaseTrue && !a.assignmentId) kind = EXEC_METRIC_EXCEPTION_RESOLUTION_TIME_NA_KINDS[`${breakdown === "month" ? "month" : "default"}_${visibilityScope}`];
            else {
                const fragKind = purchaseFragmentKind(a, purchase, EXEC_METRIC_EXCEPTION_FRAGMENT_KINDS, EXEC_METRIC_EXCEPTION_FRAGMENT_NA_KINDS, `${breakdown === "month" ? "month" : "default"}_${visibilityScope}`);
                if (fragKind) { kind = fragKind; fragment = purchase.where; }
            }
        }
        else if (purchaseTrue && a.assignmentId) {
            const labelGroup = breakdown === "status" ? "status" : breakdown === "branch" ? "branch" : breakdown === "department" ? "department" : breakdown === "age-band" ? "age_band" : "default";
            kind = metric === "operations-escalations"
                ? EXEC_METRIC_OPERATIONS_ESCALATIONS_KINDS[`${labelGroup}_${visibilityScope}`]
                : EXEC_METRIC_OPEN_OPERATIONS_EXCEPTIONS_KINDS[`${labelGroup}_${visibilityScope}`];
            if (labelGroup === "age_band") values = [now, now, now, ...values];
        }
        else if (purchaseTrue && !a.assignmentId) {
            const labelGroup = breakdown === "status" ? "status" : breakdown === "branch" ? "branch" : breakdown === "department" ? "department" : breakdown === "age-band" ? "age_band" : "default";
            kind = metric === "operations-escalations"
                ? EXEC_METRIC_ESCALATIONS_NA_KINDS[`${labelGroup}_${visibilityScope}`]
                : EXEC_METRIC_OPEN_NA_KINDS[`${labelGroup}_${visibilityScope}`];
            if (labelGroup === "age_band") values = [now, now, now, ...values];
        }
        else {
            const labelGroup = breakdown === "status" ? "status" : breakdown === "branch" ? "branch" : breakdown === "department" ? "department" : breakdown === "age-band" ? "age_band" : "default";
            const fragKind = purchaseFragmentKind(a, purchase, metric === "operations-escalations" ? EXEC_METRIC_ESCALATIONS_FRAGMENT_KINDS : EXEC_METRIC_OPEN_FRAGMENT_KINDS, metric === "operations-escalations" ? EXEC_METRIC_ESCALATIONS_FRAGMENT_NA_KINDS : EXEC_METRIC_OPEN_FRAGMENT_NA_KINDS, `${labelGroup}_${visibilityScope}`);
            if (fragKind) { kind = fragKind; fragment = purchase.where; if (labelGroup === "age_band") values = [now, now, now, ...values]; }
        }
    }
    if (id === "routines") {
        const [mode, projectMode] = await Promise.all([appsPackageEnforcementMode(), projectsPackageEnforcementMode()]);
        const routineArgs = mode === 'enforced' || projectMode === 'enforced' ? [a.companyId,a.branchId,a.departmentId,...(await currentAssignmentReadScope(a,'workforce_actor_scope')).args,a.userId,a.assignmentId,...(projectMode === 'enforced' ? [a.role] : [])] : [];
        values = [...scopeArgs, a.userId,...routineArgs];
        if (!routineArgs.length) kind = OPERATIONS_RD_EXEC_METRIC_ROUTINES;
        else if ((kind = await routinesEnforcedKind(routineArgs))) { /* enforced-shape kind above; values unchanged */ }
    }
    let plannedKind = '', plannedValues = values, raw: RawMetricRow[];
    if (kind) {
        const planned = fragment ? await nativeOperationsFragmentReadSql(kind, values, fragment) : await nativeOperationsReadSql(kind, values);
        raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
        plannedKind = kind;
        plannedValues = [...planned.values];
    } else {
        // Fail-closed: every typed metric arm above selects a kind; an
        // unselected shape is an invalid fragment class and the planner
        // rejects the empty kind instead of executing composed SQL.
        const planned = await nativeOperationsReadSql('', values);
        raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    }
    return { raw, referenceAtOverride, source: async (group, reported) => {const current=await workMetricHistoryAccess(sourceDb,a);if(current[id as keyof typeof current]===false)throw new ApiError(403,'METRIC_SOURCE_UNAVAILABLE','The current Work source authority changed.');return nativeMetricSources(a, { metric: id, owner: "operations", kind: plannedKind, values: plannedValues, selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
