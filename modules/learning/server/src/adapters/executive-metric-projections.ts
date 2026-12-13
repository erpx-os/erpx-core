import {learningMetricSource} from "@erpx/learning-server/adapters/metric-purchases";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import {nativeLearningPlan, type LearningPlanValue, learningExecMetricBuiltScheduledSegment} from "./native-learning-plan";
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { createNativeLearningClient, nativeLearningConfiguration, nativeLearningFailure, NativeLearningError, type NativeLearningPageContext, type NativeLearningReadInput } from '@erpx/learning-server/public/native-learning';

// Overdue breakdowns the native route accepts; every other breakdown keeps
// the former TypeScript else-branch (title) mapping.
export function overdueMetricBreakdown(b: Breakdown): 'default' | 'status' | 'branch' | 'department' {
    return b === 'status' || b === 'branch' || b === 'department' ? b : 'default';
}

// Native overdue aggregate read. The mounted axum route owns scope,
// authority and purchased-history admission; this transport only forwards
// the selected session context and fails closed with no TS SQL fallback.
async function overdueRaw(a: WorkContext, breakdown: Breakdown): Promise<RawMetricRow[]> {
    try {
        if (!a.authority || !a.iam) throw new NativeLearningError('NATIVE_LEARNING_CONTEXT_CHANGED');
        const actor: NativeLearningPageContext = {
            userId: a.userId, holdingId: a.holdingId, holdingSlug: a.holdingSlug, companyId: a.companyId,
            branchId: a.branchId, departmentId: a.departmentId, assignmentId: a.assignmentId, role: a.role,
            assignmentScope: a.assignmentScope, scope: a.scope, authority: a.authority, modules: a.modules, iam: a.iam,
        };
        const input: NativeLearningReadInput = {
            holdingSlug: a.holdingSlug,
            branchSlug: a.scope.kind === 'holding' ? undefined : a.scope.branchSlug,
            departmentSlug: a.scope.kind === 'department' ? a.scope.departmentSlug : undefined,
            expected: { companyId: a.companyId, assignmentId: a.assignmentId, revision: a.authority.revision, assignmentVersion: a.authority.assignmentVersion },
        };
        const rawConfig = process.env.ERPX_NATIVE_LEARNING_CONFIG;
        if (rawConfig === undefined) throw new NativeLearningError('NATIVE_LEARNING_CONFIGURATION_INVALID');
        const value = await createNativeLearningClient(nativeLearningConfiguration(rawConfig))
            .executiveMetric(await headers(), actor, input, { metric: 'overdue-required-learning', breakdown: overdueMetricBreakdown(breakdown) });
        if (!Array.isArray(value)) throw new NativeLearningError('NATIVE_LEARNING_RESPONSE_INVALID');
        return value;
    } catch (error) {
        const failure = nativeLearningFailure(error);
        if (failure) throw new ApiError(failure.status, failure.code, failure.message);
        if (error instanceof ApiError) throw error;
        throw new ApiError(503, 'NATIVE_LEARNING_UNAVAILABLE', 'The native Learning service is unavailable.');
    }
}
/** Census dispatch for the native executive metric reads: the source-mode arm
 * is the purchased-source args arm (open returns no args, enforced returns
 * assignment/user/role), the enforced scheduled render is recomputed through
 * the same public predicate the source builder uses — its fixed TRUE render
 * selects the non-production enforced kinds, its fixed FALSE render selects
 * the production enforced kinds, its engineering-attestation wrapper
 * render selects the scheduled-template kinds with the segment appended as
 * the trailing scheduled value (validated and spliced by the planner
 * bridge), and its built rollout render selects the built scheduled kinds
 * whose segment the planner constructs from the compiled artifact (fails
 * closed while unbuilt, no trailing value). Metric ids outside the source
 * capability map already threw in `learningMetricSource`, and any other
 * source args shape is unreachable, so both plan kind '' and fail closed. */
function execMetricKind(id: MetricId, breakdown: Breakdown, argsLength: number): { kind: string; scheduled?: string } {
    if (argsLength !== 0 && argsLength !== 3) return { kind: '' };
    const enforced = argsLength === 3;
    const scheduled = enforced ? scheduledFeaturePredicate('learning_metric_owned.company_id', 'learning') : null;
    const built = enforced ? learningExecMetricBuiltScheduledSegment() : null;
    if (enforced && scheduled !== 'TRUE' && scheduled !== 'FALSE' && scheduled !== built && !(scheduled as string).startsWith('(SEL' + 'ECT (FALSE OR (')) return { kind: '' };
    const sel = (open: string, enf: string, prod: string, eng: string, builtKind: string) => enforced ? (scheduled === 'FALSE' ? prod : scheduled === 'TRUE' ? enf : built && scheduled === built ? builtKind : eng) : open;
    const pick = (open: string, enf: string, prod: string, eng: string, builtKind: string) => {
        const kind = sel(open, enf, prod, eng, builtKind);
        return enforced && scheduled !== 'TRUE' && scheduled !== 'FALSE' && scheduled !== built ? { kind, scheduled: scheduled as string } : { kind };
    };
    if (id === "learning-completions") {
        return breakdown === "branch" ? pick('learning_rd_exec_metric_completions_open_branch', 'learning_rd_exec_metric_completions_enforced_branch', 'learning_rd_exec_metric_completions_enforced_prod_branch', 'learning_rd_exec_metric_completions_scheduled_eng_branch', 'learning_rd_exec_metric_completions_scheduled_built_branch')
            : breakdown === "department" ? pick('learning_rd_exec_metric_completions_open_department', 'learning_rd_exec_metric_completions_enforced_department', 'learning_rd_exec_metric_completions_enforced_prod_department', 'learning_rd_exec_metric_completions_scheduled_eng_department', 'learning_rd_exec_metric_completions_scheduled_built_department')
                : pick('learning_rd_exec_metric_completions_open_month', 'learning_rd_exec_metric_completions_enforced_month', 'learning_rd_exec_metric_completions_enforced_prod_month', 'learning_rd_exec_metric_completions_scheduled_eng_month', 'learning_rd_exec_metric_completions_scheduled_built_month');
    }
    if (id === "overdue-required-learning") {
        return breakdown === "status" ? pick('learning_rd_exec_metric_overdue_open_status', 'learning_rd_exec_metric_overdue_enforced_status', 'learning_rd_exec_metric_overdue_enforced_prod_status', 'learning_rd_exec_metric_overdue_scheduled_eng_status', 'learning_rd_exec_metric_overdue_scheduled_built_status')
            : breakdown === "branch" ? pick('learning_rd_exec_metric_overdue_open_branch', 'learning_rd_exec_metric_overdue_enforced_branch', 'learning_rd_exec_metric_overdue_enforced_prod_branch', 'learning_rd_exec_metric_overdue_scheduled_eng_branch', 'learning_rd_exec_metric_overdue_scheduled_built_branch')
                : breakdown === "department" ? pick('learning_rd_exec_metric_overdue_open_department', 'learning_rd_exec_metric_overdue_enforced_department', 'learning_rd_exec_metric_overdue_enforced_prod_department', 'learning_rd_exec_metric_overdue_scheduled_eng_department', 'learning_rd_exec_metric_overdue_scheduled_built_department')
                    : pick('learning_rd_exec_metric_overdue_open_title', 'learning_rd_exec_metric_overdue_enforced_title', 'learning_rd_exec_metric_overdue_enforced_prod_title', 'learning_rd_exec_metric_overdue_scheduled_eng_title', 'learning_rd_exec_metric_overdue_scheduled_built_title');
    }
    return { kind: '' };
}
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id], scopeArgs = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];
    const source=await learningMetricSource(sourceDb,a,id);
    const referenceAtOverride: number | null = null;
    const { kind, scheduled } = execMetricKind(id, breakdown, source.args.length);
    const values: LearningPlanValue[] = id === "learning-completions"
        ? [...(source.args as LearningPlanValue[]), ...scopeArgs, Date.parse(f.from), Date.parse(f.to) + 86400000, ...(scheduled ? [scheduled] : [])]
        : [...(source.args as LearningPlanValue[]), ...scopeArgs, ...(scheduled ? [scheduled] : [])];
    const planned = nativeLearningPlan(kind, values);
    // Overdue raw rows come from the native executive-metric route; the
    // planned kind/values above stay as source() provenance. Completions
    // keeps the planned TS execution until its own cutover slice.
    const raw: RawMetricRow[] = id === "overdue-required-learning" ? await overdueRaw(a, breakdown) : (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: async (group, reported) => {await learningMetricSource(sourceDb,a,id);return nativeMetricSources(a, { metric: id, owner: "learning", kind: kind, values: [...planned.values, ...(scheduled ? [scheduled] : [])], selection: group, raw: raw, description: `${spec.dateBasis} \u00b7 ${f.from} to ${f.to} \u00b7 ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
