import {benefitMetricHistoryAccess} from "@erpx/benefits-server/adapters/record-purchases";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {currentAssignmentReadScope} from "@erpx/identity-access-server/public/record-source-authority";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativeBenefitReadPlan, validateEngScheduled } from "@erpx/benefits-server/adapters/native-benefit-read";
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
/** Executive metric main-read kinds (9 census statements per metric in
 * `native_owner_read_sql.rs`) plus the active-elections enforced source
 * kinds (all 16 census shapes; the auth+hr shapes bind 65/67 values
 * under the raised 72-bind bridge/service cap, with ENG templates for
 * their FALSE/engineering scheduled forms). Dispatch is exact: a kind is selected only when the
 * structured scope facts would dispatch to the byte-identical registered statement —
 * the open scope, or an enforced scope whose permission fact,
 * current-assignment bind count (22/26/28/32 scope args) and scheduled
 * predicate form all match a census shape. Every other shape
 * dispatches to the parameterized ENG template kinds (scheduled string
 * revalidated here and spliced by the Rust planner; main-read company
 * expression `workforce_actor_scope.company_id`, source-drilldown slots
 * additionally `benefit_source.company_id`), or fails closed with 503
 * when no ENG kind matches or validation fails. No TypeScript SQL
 * builder or fallback composition remains in this file. */
/** Structured main-read scope: the binds and classifier facts the native
 * kind dispatch consumes, computed directly from the actor. No SQL fragment
 * is rendered; `scheduledTrue` is the census (production TRUE) form of the
 * scheduled predicate. */
type ExecMetricScope = Readonly<{ open: boolean; permitted: boolean; scheduledTrue: boolean; args: (string | number | null)[] }>;
async function execMetricScope(a: WorkContext): Promise<ExecMetricScope> {
    if (await peoplePackageEnforcementMode() !== "enforced") return { open: true, permitted: false, scheduledTrue: false, args: [] };
    const current = currentAssignmentReadScope(a, "workforce_actor_scope");
    const permitted = hasModuleAccess(a.modules, "benefits") && hasPermission(a, "records.read");
    const scheduledTrue = scheduledFeaturePredicate('workforce_actor_scope.company_id', 'benefits') === 'TRUE';
    return { open: false, permitted, scheduledTrue, args: [a.companyId, a.branchId, a.departmentId, ...current.args, a.role, a.companyId, a.assignmentId] };
}
/** Structured drilldown scope: the private actual-election reader facts.
 * Aggregate counts stay the coarse Company facts; drilldown additionally
 * retains the private election reader policy (review binds when held). */
type ExecMetricPrivateScope = Readonly<{ review: boolean; scheduledTrue: boolean; args: (string | number | null)[] }>;
async function execMetricPrivateScope(a: WorkContext): Promise<ExecMetricPrivateScope | null> {
    if (await peoplePackageEnforcementMode() !== "enforced") return null;
    const current = currentAssignmentReadScope(a, "workforce_actor_scope");
    const review = hasPermission(a, "benefits.review");
    const scheduledTrue = scheduledFeaturePredicate('benefit_source.company_id', 'benefits') === 'TRUE';
    return { review, scheduledTrue, args: [a.branchId, a.departmentId, ...current.args, a.role, a.companyId, a.assignmentId, a.userId, ...(review ? [a.role, a.companyId] : [])] };
}
const publishedPlansKind = (scope: ExecMetricScope): string => {
    const argsLength = scope.args.length;
    if (scope.open && argsLength === 0) return 'benefits_rd_exec_metric_published_plans_open';
    if (scope.open || !scope.scheduledTrue) return '';
    const current = argsLength === 22 ? 'noauth_nohr' : argsLength === 26 ? 'noauth_hr' : argsLength === 28 ? 'auth_nohr' : argsLength === 32 ? 'auth_hr' : '';
    const permitted = scope.permitted ? 'perm' : 'noperm';
    if (!current || !permitted) return '';
    const kinds: Record<string, string> = {
        perm_noauth_nohr: 'benefits_rd_exec_metric_published_plans_enforced_perm_noauth_nohr',
        perm_noauth_hr: 'benefits_rd_exec_metric_published_plans_enforced_perm_noauth_hr',
        perm_auth_nohr: 'benefits_rd_exec_metric_published_plans_enforced_perm_auth_nohr',
        perm_auth_hr: 'benefits_rd_exec_metric_published_plans_enforced_perm_auth_hr',
        noperm_noauth_nohr: 'benefits_rd_exec_metric_published_plans_enforced_noperm_noauth_nohr',
        noperm_noauth_hr: 'benefits_rd_exec_metric_published_plans_enforced_noperm_noauth_hr',
        noperm_auth_nohr: 'benefits_rd_exec_metric_published_plans_enforced_noperm_auth_nohr',
        noperm_auth_hr: 'benefits_rd_exec_metric_published_plans_enforced_noperm_auth_hr',
    };
    return kinds[`${permitted}_${current}`] ?? '';
};
const activeElectionsKind = (scope: ExecMetricScope): string => {
    const argsLength = scope.args.length;
    if (scope.open && argsLength === 0) return 'benefits_rd_exec_metric_active_elections_open';
    if (scope.open || !scope.scheduledTrue) return '';
    const current = argsLength === 22 ? 'noauth_nohr' : argsLength === 26 ? 'noauth_hr' : argsLength === 28 ? 'auth_nohr' : argsLength === 32 ? 'auth_hr' : '';
    const permitted = scope.permitted ? 'perm' : 'noperm';
    if (!current || !permitted) return '';
    const kinds: Record<string, string> = {
        perm_noauth_nohr: 'benefits_rd_exec_metric_active_elections_enforced_perm_noauth_nohr',
        perm_noauth_hr: 'benefits_rd_exec_metric_active_elections_enforced_perm_noauth_hr',
        perm_auth_nohr: 'benefits_rd_exec_metric_active_elections_enforced_perm_auth_nohr',
        perm_auth_hr: 'benefits_rd_exec_metric_active_elections_enforced_perm_auth_hr',
        noperm_noauth_nohr: 'benefits_rd_exec_metric_active_elections_enforced_noperm_noauth_nohr',
        noperm_noauth_hr: 'benefits_rd_exec_metric_active_elections_enforced_noperm_noauth_hr',
        noperm_auth_nohr: 'benefits_rd_exec_metric_active_elections_enforced_noperm_auth_nohr',
        noperm_auth_hr: 'benefits_rd_exec_metric_active_elections_enforced_noperm_auth_hr',
    };
    return kinds[`${permitted}_${current}`] ?? '';
};
const activeSourceKind = (scope: ExecMetricScope, mainBindsLength: number, privateScope: ExecMetricPrivateScope): string => {
    const scopeArgsLength = scope.args.length, privateArgsLength = privateScope.args.length;
    if (scope.open || !scope.scheduledTrue || !privateScope.scheduledTrue) return '';
    const shapes: Record<number, { current: string; mainBinds: number; privateArgs: number }> = {
        22: { current: 'noauth_nohr', mainBinds: 23, privateArgs: 22 },
        26: { current: 'noauth_hr', mainBinds: 27, privateArgs: 26 },
        28: { current: 'auth_nohr', mainBinds: 29, privateArgs: 28 },
        32: { current: 'auth_hr', mainBinds: 33, privateArgs: 32 },
    };
    const shape = shapes[scopeArgsLength];
    if (!shape || mainBindsLength !== shape.mainBinds) return '';
    const permitted = scope.permitted ? 'perm' : 'noperm';
    const review = privateScope.review ? 'rev' : 'norev';
    if (privateArgsLength !== shape.privateArgs + (review === 'rev' ? 2 : 0)) return '';
    const kinds: Record<string, string> = {
        perm_noauth_nohr_norev: 'benefits_rd_exec_metric_active_elections_source_enforced_perm_noauth_nohr_norev',
        perm_noauth_nohr_rev: 'benefits_rd_exec_metric_active_elections_source_enforced_perm_noauth_nohr_rev',
        perm_noauth_hr_norev: 'benefits_rd_exec_metric_active_elections_source_enforced_perm_noauth_hr_norev',
        perm_noauth_hr_rev: 'benefits_rd_exec_metric_active_elections_source_enforced_perm_noauth_hr_rev',
        perm_auth_nohr_norev: 'benefits_rd_exec_metric_active_elections_source_enforced_perm_auth_nohr_norev',
        perm_auth_nohr_rev: 'benefits_rd_exec_metric_active_elections_source_enforced_perm_auth_nohr_rev',
        noperm_noauth_nohr_norev: 'benefits_rd_exec_metric_active_elections_source_enforced_noperm_noauth_nohr_norev',
        noperm_noauth_nohr_rev: 'benefits_rd_exec_metric_active_elections_source_enforced_noperm_noauth_nohr_rev',
        noperm_noauth_hr_norev: 'benefits_rd_exec_metric_active_elections_source_enforced_noperm_noauth_hr_norev',
        noperm_noauth_hr_rev: 'benefits_rd_exec_metric_active_elections_source_enforced_noperm_noauth_hr_rev',
        noperm_auth_nohr_norev: 'benefits_rd_exec_metric_active_elections_source_enforced_noperm_auth_nohr_norev',
        noperm_auth_nohr_rev: 'benefits_rd_exec_metric_active_elections_source_enforced_noperm_auth_nohr_rev',
        perm_auth_hr_rev: 'benefits_rd_exec_metric_active_elections_source_enforced_perm_auth_hr_rev',
        perm_auth_hr_norev: 'benefits_rd_exec_metric_active_elections_source_enforced_perm_auth_hr_norev',
        noperm_auth_hr_rev: 'benefits_rd_exec_metric_active_elections_source_enforced_noperm_auth_hr_rev',
        noperm_auth_hr_norev: 'benefits_rd_exec_metric_active_elections_source_enforced_noperm_auth_hr_norev',
    };
    return kinds[`${permitted}_${shape.current}_${review}`] ?? '';
};
const execEngKind=(scope:ExecMetricScope,id:MetricId):string=>{
    if(id!=="active-benefit-elections"&&id!=="published-benefit-plans")return '';
    const argsLength=scope.args.length;
    const current=argsLength===22?'noauth_nohr':argsLength===26?'noauth_hr':argsLength===28?'auth_nohr':argsLength===32?'auth_hr':'';
    const permitted=scope.open?'':scope.permitted?'perm':'noperm';
    if(!current||!permitted)return '';
    const kinds:Record<string,string>=id==="active-benefit-elections"?{
        perm_noauth_nohr: 'benefits_rd_exec_metric_active_elections_eng_perm_noauth_nohr',
        perm_noauth_hr: 'benefits_rd_exec_metric_active_elections_eng_perm_noauth_hr',
        perm_auth_nohr: 'benefits_rd_exec_metric_active_elections_eng_perm_auth_nohr',
        perm_auth_hr: 'benefits_rd_exec_metric_active_elections_eng_perm_auth_hr',
        noperm_noauth_nohr: 'benefits_rd_exec_metric_active_elections_eng_noperm_noauth_nohr',
        noperm_noauth_hr: 'benefits_rd_exec_metric_active_elections_eng_noperm_noauth_hr',
        noperm_auth_nohr: 'benefits_rd_exec_metric_active_elections_eng_noperm_auth_nohr',
        noperm_auth_hr: 'benefits_rd_exec_metric_active_elections_eng_noperm_auth_hr',
    }:{
        perm_noauth_nohr: 'benefits_rd_exec_metric_published_plans_eng_perm_noauth_nohr',
        perm_noauth_hr: 'benefits_rd_exec_metric_published_plans_eng_perm_noauth_hr',
        perm_auth_nohr: 'benefits_rd_exec_metric_published_plans_eng_perm_auth_nohr',
        perm_auth_hr: 'benefits_rd_exec_metric_published_plans_eng_perm_auth_hr',
        noperm_noauth_nohr: 'benefits_rd_exec_metric_published_plans_eng_noperm_noauth_nohr',
        noperm_noauth_hr: 'benefits_rd_exec_metric_published_plans_eng_noperm_noauth_hr',
        noperm_auth_nohr: 'benefits_rd_exec_metric_published_plans_eng_noperm_auth_nohr',
        noperm_auth_hr: 'benefits_rd_exec_metric_published_plans_eng_noperm_auth_hr',
    };
    return kinds[`${permitted}_${current}`]??'';
};
const activeSourceEngKind = (scope: ExecMetricScope, mainBindsLength: number, privateScope: ExecMetricPrivateScope): string => {
    const scopeArgsLength = scope.args.length, privateArgsLength = privateScope.args.length;
    const shapes: Record<number, { current: string; mainBinds: number; privateArgs: number }> = {
        22: { current: 'noauth_nohr', mainBinds: 23, privateArgs: 22 },
        26: { current: 'noauth_hr', mainBinds: 27, privateArgs: 26 },
        28: { current: 'auth_nohr', mainBinds: 29, privateArgs: 28 },
        32: { current: 'auth_hr', mainBinds: 33, privateArgs: 32 },
    };
    const shape = shapes[scopeArgsLength];
    if (!shape || mainBindsLength !== shape.mainBinds) return '';
    const permitted = scope.open ? '' : scope.permitted ? 'perm' : 'noperm';
    const review = privateScope.review ? 'rev' : 'norev';
    if (!permitted || !review || privateArgsLength !== shape.privateArgs + (review === 'rev' ? 2 : 0)) return '';
    const kinds: Record<string, string> = {
        perm_auth_hr_rev: 'benefits_rd_exec_metric_active_elections_source_eng_perm_auth_hr_rev',
        perm_auth_hr_norev: 'benefits_rd_exec_metric_active_elections_source_eng_perm_auth_hr_norev',
        noperm_auth_hr_rev: 'benefits_rd_exec_metric_active_elections_source_eng_noperm_auth_hr_rev',
        noperm_auth_hr_norev: 'benefits_rd_exec_metric_active_elections_source_eng_noperm_auth_hr_norev',
        perm_noauth_nohr_rev: 'benefits_rd_exec_metric_active_elections_source_eng_perm_noauth_nohr_rev',
        perm_noauth_hr_rev: 'benefits_rd_exec_metric_active_elections_source_eng_perm_noauth_hr_rev',
        perm_auth_nohr_rev: 'benefits_rd_exec_metric_active_elections_source_eng_perm_auth_nohr_rev',
        perm_noauth_nohr_norev: 'benefits_rd_exec_metric_active_elections_source_eng_perm_noauth_nohr_norev',
        perm_noauth_hr_norev: 'benefits_rd_exec_metric_active_elections_source_eng_perm_noauth_hr_norev',
        perm_auth_nohr_norev: 'benefits_rd_exec_metric_active_elections_source_eng_perm_auth_nohr_norev',
        noperm_noauth_nohr_rev: 'benefits_rd_exec_metric_active_elections_source_eng_noperm_noauth_nohr_rev',
        noperm_auth_nohr_rev: 'benefits_rd_exec_metric_active_elections_source_eng_noperm_auth_nohr_rev',
        noperm_noauth_nohr_norev: 'benefits_rd_exec_metric_active_elections_source_eng_noperm_noauth_nohr_norev',
        noperm_noauth_hr_norev: 'benefits_rd_exec_metric_active_elections_source_eng_noperm_noauth_hr_norev',
        noperm_auth_nohr_norev: 'benefits_rd_exec_metric_active_elections_source_eng_noperm_auth_nohr_norev',
        noperm_noauth_hr_rev: 'benefits_rd_exec_metric_active_elections_source_eng_noperm_noauth_hr_rev',
    };
    return kinds[`${permitted}_${shape.current}_${review}`] ?? '';
};
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, _breakdown: Breakdown): Promise<MetricSnapshot> {
    void _breakdown;
    const access=await benefitMetricHistoryAccess(sourceDb,a);if(access[id as keyof typeof access]===false)throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","This Benefits metric requires its purchased history and current source authority.");
    const scope=await execMetricScope(a);
    const spec = specs[id];
    let values: unknown[] = [], kind = '';
    const referenceAtOverride: number | null = null;
    if (id === "active-benefit-elections") {
        values = [a.companyId,...scope.args];
        kind = activeElectionsKind(scope);
    }
    if (id === "published-benefit-plans") {
        values = [a.companyId,...scope.args];
        kind = publishedPlansKind(scope);
    }
    let plannedKind = '', plannedValues = values, raw: RawMetricRow[];
    if (kind) {
        const planned = await nativeBenefitReadPlan(kind, values);
        raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
        plannedKind = kind;
        plannedValues = [...planned.values];
    } else {
        const scheduled = scheduledFeaturePredicate('workforce_actor_scope.company_id','benefits'), engKind = execEngKind(scope, id);
        if (!engKind || !validateEngScheduled(scheduled, 'workforce_actor_scope.company_id')) throw new ApiError(503,"BENEFIT_OWNER_READ_UNAVAILABLE","The native Benefits read service is unavailable.");
        const planned = await nativeBenefitReadPlan(engKind, [...values, scheduled]);
        raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
        plannedKind = engKind;
        plannedValues = [...planned.values];
    }
    return { raw, referenceAtOverride, source: async (group, reported) => {
        const current=await benefitMetricHistoryAccess(sourceDb,a);if(current[id as keyof typeof current]===false)throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","The Benefits source authority changed.");
        const privateScope=id==="active-benefit-elections"?await execMetricPrivateScope(a):null;
        const description=`${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`;
        if(privateScope){
            const sourceKind=activeSourceKind(scope, plannedValues.length, privateScope);
            if(sourceKind){
                const sourcePlanned=await nativeBenefitReadPlan(sourceKind, [...plannedValues, ...privateScope.args]);
                return nativeMetricSources(a, { metric: id, owner: "benefits", kind: sourceKind, values: [...sourcePlanned.values], selection: group, raw: raw, description: description, reported: reported });
            }
            const engSourceKind=activeSourceEngKind(scope, plannedValues.length, privateScope);
            const schedMain=scheduledFeaturePredicate('workforce_actor_scope.company_id','benefits'),schedPriv=scheduledFeaturePredicate('benefit_source.company_id','benefits');
            if(!engSourceKind||!validateEngScheduled(schedMain,'workforce_actor_scope.company_id')||!validateEngScheduled(schedPriv,'benefit_source.company_id'))throw new ApiError(503,"BENEFIT_OWNER_READ_UNAVAILABLE","The native Benefits read service is unavailable.");
            const engPlanned=await nativeBenefitReadPlan(engSourceKind, [...plannedValues, ...privateScope.args, schedMain, schedPriv]);
            return nativeMetricSources(a, { metric: id, owner: "benefits", kind: engSourceKind, values: [...engPlanned.values], selection: group, raw: raw, description: description, reported: reported });
        }
        return nativeMetricSources(a, { metric: id, owner: "benefits", kind: plannedKind, values: plannedValues, selection: group, raw: raw, description: description, reported: reported });
    }, watermarks: async () => [] };
}
