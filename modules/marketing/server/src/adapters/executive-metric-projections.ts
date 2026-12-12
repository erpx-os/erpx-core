import {marketingMetricSource} from "@erpx/marketing-server/adapters/metric-purchases";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativeMarketingPlan, type NativeMarketingReadScope } from "./native-marketing-read";
/** Native executive metric projection. The owner registry resolves each closed
 * (metric, source-mode, collapsed-breakdown) kind to the exact statement the
 * retired TypeScript composition rendered; this module composes no SQL. The
 * breakdown dispatch collapses every Breakdown value except the named labels
 * onto the candidate status label and the engagement month label, so an
 * unhandled metric or source shape plans kind '' and fails closed in the
 * bridge. The retained `marketingMetricSource` authority gate still runs
 * first, so unsupported ids and unavailable history keep their exact errors. */
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    const purchased = await marketingMetricSource(sourceDb, a, id);
    const referenceAtOverride: number | null = null;
    let kind = '';
    if (id === "marketing-lead-candidates") {
        kind = purchased.enforced
            ? breakdown === "month" ? 'marketing-exec-metric-candidate-enforced-month'
                : breakdown === "branch" ? 'marketing-exec-metric-candidate-enforced-branch'
                    : breakdown === "department" ? 'marketing-exec-metric-candidate-enforced-department'
                        : 'marketing-exec-metric-candidate-enforced-status'
            : !purchased.enforced
                ? breakdown === "month" ? 'marketing-exec-metric-candidate-open-month'
                    : breakdown === "branch" ? 'marketing-exec-metric-candidate-open-branch'
                        : breakdown === "department" ? 'marketing-exec-metric-candidate-open-department'
                            : 'marketing-exec-metric-candidate-open-status'
                : '';
    }
    if (id === "marketing-engagement-events") {
        kind = purchased.enforced
            ? breakdown === "status" ? 'marketing-exec-metric-engagement-enforced-status'
                : breakdown === "branch" ? 'marketing-exec-metric-engagement-enforced-branch'
                    : breakdown === "department" ? 'marketing-exec-metric-engagement-enforced-department'
                        : 'marketing-exec-metric-engagement-enforced-month'
            : !purchased.enforced
                ? breakdown === "status" ? 'marketing-exec-metric-engagement-open-status'
                    : breakdown === "branch" ? 'marketing-exec-metric-engagement-open-branch'
                        : breakdown === "department" ? 'marketing-exec-metric-engagement-open-department'
                            : 'marketing-exec-metric-engagement-open-month'
                : '';
    }
    const scope: NativeMarketingReadScope = {
        companyId: a.companyId,
        branchId: a.branchId,
        departmentId: a.departmentId,
        ...(purchased.enforced ? { assignmentId: a.assignmentId, userId: a.userId, role: a.role } : {}),
        ...(id === "marketing-engagement-events" ? { fromMs: Date.parse(f.from), toMs: Date.parse(f.to) + 86400000 } : {}),
    };
    const planned = await nativeMarketingPlan(kind, scope);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: async (group, reported) => {await marketingMetricSource(sourceDb,a,id);return nativeMetricSources(a, { metric: id, owner: "marketing", kind: kind, values: [...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
