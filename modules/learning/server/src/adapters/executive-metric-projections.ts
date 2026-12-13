import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSourceGroup } from '@erpx/platform-runtime-server/domain/executive/metric-sources';
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { createNativeLearningClient, nativeLearningConfiguration, nativeLearningFailure, NativeLearningError, type NativeLearningExecutiveMetric, type NativeLearningMetricAccess, type NativeLearningMetricRow, type NativeLearningMetricSourcePage, type NativeLearningPageContext, type NativeLearningReadInput } from '@erpx/learning-server/public/native-learning';

export type LearningMetricHistory = Record<'learning-completions' | 'overdue-required-learning', boolean>;

// Overdue breakdowns the native route accepts; every other breakdown keeps
// the former TypeScript else-branch (title) mapping.
export function overdueMetricBreakdown(b: Breakdown): 'default' | 'status' | 'branch' | 'department' {
    return b === 'status' || b === 'branch' || b === 'department' ? b : 'default';
}

export function completionsMetricBreakdown(b: Breakdown): 'month' | 'branch' | 'department' {
    return b === 'branch' || b === 'department' || b === 'month' ? b : 'month';
}

const unsupported = (): never => { throw new ApiError(422, 'METRIC_UNSUPPORTED', 'This Learning metric has no owner source.'); };
const unavailable = (): never => { throw new ApiError(503, 'NATIVE_LEARNING_UNAVAILABLE', 'The native Learning reader is unavailable.'); };

type MetricQuery =
    | { metric: 'learning-completions'; breakdown: 'default' | 'month' | 'branch' | 'department'; from: number; toExclusive: number }
    | { metric: 'overdue-required-learning'; breakdown: 'default' | 'status' | 'branch' | 'department' };

function metricQuery(id: MetricId, f: Filters, breakdown: Breakdown): MetricQuery {
    if (id === 'learning-completions') return { metric: id, breakdown: completionsMetricBreakdown(breakdown), from: Date.parse(f.from), toExclusive: Date.parse(f.to) + 86400000 };
    if (id === 'overdue-required-learning') return { metric: id, breakdown: overdueMetricBreakdown(breakdown) };
    return unsupported();
}

// The route requires a closed range for completions even on the access-only
// gate; the owner returns before reading it, so the range is wire-only.
function accessQuery(id: 'learning-completions' | 'overdue-required-learning'): NativeLearningExecutiveMetric {
    return id === 'learning-completions'
        ? { metric: id, breakdown: 'default', from: 0, toExclusive: 1, accessOnly: true }
        : { metric: id, breakdown: 'default', accessOnly: true };
}

function sourceQuery(query: MetricQuery, group: MetricSourceGroup): NativeLearningExecutiveMetric {
    const source = { label: group.label, ...(group.unit !== undefined ? { unit: group.unit } : {}), page: group.page, ...(group.recordId !== undefined ? { recordId: group.recordId } : {}) };
    return query.metric === 'learning-completions' ? { ...query, source } : { ...query, source };
}

// Native executive-metric reads. The mounted axum route owns scope,
// authority and purchased-history admission; this transport only forwards
// the selected session context and fails closed with no TS SQL fallback.
async function callNative(a: WorkContext, query: NativeLearningExecutiveMetric): Promise<NativeLearningMetricRow[] | NativeLearningMetricSourcePage | NativeLearningMetricAccess> {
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
        return await createNativeLearningClient(nativeLearningConfiguration(rawConfig)).executiveMetric(await headers(), actor, input, query);
    } catch (error) {
        const failure = nativeLearningFailure(error);
        if (failure) throw new ApiError(failure.status, failure.code, failure.message);
        if (error instanceof ApiError) throw error;
        throw new ApiError(503, 'NATIVE_LEARNING_UNAVAILABLE', 'The native Learning service is unavailable.');
    }
}

export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    void sourceDb;
    const query = metricQuery(id, f, breakdown);
    const spec = specs[id];
    const value = await callNative(a, query);
    if (!Array.isArray(value)) return unavailable();
    const raw: RawMetricRow[] = value;
    const description = `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`;
    return {
        raw, referenceAtOverride: null,
        source: async (group, reported) => {
            const page = await callNative(a, sourceQuery(query, group));
            if (Array.isArray(page) || !('rows' in page)) return unavailable();
            return { row: { name: group.label, reported_total: reported, description }, rows: page.rows, page: page.page, hasNext: page.hasNext };
        },
        watermarks: async () => [],
    };
}

/** Purchased-history access per metric via the native access-only gate: the
 * owner applies the enforced-mode capability history check (learn.assignments,
 * plus learn.results for completions) and admits freely otherwise. A 403 from
 * that gate or the permission check means unavailable, never a TS fallback. */
export async function learningMetricHistoryAccess(a: WorkContext): Promise<LearningMetricHistory> {
    const available = async (id: 'learning-completions' | 'overdue-required-learning'): Promise<boolean> => {
        try {
            const value = await callNative(a, accessQuery(id));
            if (Array.isArray(value) || !('available' in value) || value.available !== true) return unavailable();
            return true;
        } catch (error) {
            if (error instanceof ApiError && error.status === 403 && (error.code === 'METRIC_SOURCE_UNAVAILABLE' || error.code === 'PERMISSION_REQUIRED')) return false;
            throw error;
        }
    };
    const [completions, overdue] = await Promise.all([available('learning-completions'), available('overdue-required-learning')]);
    return { 'learning-completions': completions, 'overdue-required-learning': overdue };
}
