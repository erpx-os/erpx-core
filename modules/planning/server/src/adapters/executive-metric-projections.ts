import {requireManufacturingPurchasedRead} from "@erpx/manufacturing-server/public/purchases";
import {manufacturingPackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativePlanningPlan } from "./native-lane-36/client";
/** Census dispatch for the native executive metric reads: breakdown collapses
 * to status/branch/month exactly as the retired label branches did, and the
 * enforced arm is the manufacturing package mode after the purchased-read
 * gate (the RD enforced binds are the four scope binds [department,
 * assignment, user, role]; the open arm has none). Ids outside the three
 * Planning metrics fail closed; the composition only routes those three ids here. */
function execMetricKind(id: MetricId, breakdown: Breakdown, enforced: boolean): string | null {
    const shape = breakdown === "status" ? "STATUS" : breakdown === "branch" ? "BRANCH" : "MONTH";
    if (id === "planning-shortage-scenarios") return enforced
        ? shape === "STATUS" ? "executive-metrics.planning-shortage-scenarios.enforced.status" : shape === "BRANCH" ? "executive-metrics.planning-shortage-scenarios.enforced.branch" : "executive-metrics.planning-shortage-scenarios.enforced.month"
        : shape === "STATUS" ? "executive-metrics.planning-shortage-scenarios.open.status" : shape === "BRANCH" ? "executive-metrics.planning-shortage-scenarios.open.branch" : "executive-metrics.planning-shortage-scenarios.open.month";
    if (id === "proposed-planning-recommendations") return enforced
        ? shape === "STATUS" ? "executive-metrics.proposed-planning-recommendations.enforced.status" : shape === "BRANCH" ? "executive-metrics.proposed-planning-recommendations.enforced.branch" : "executive-metrics.proposed-planning-recommendations.enforced.month"
        : shape === "STATUS" ? "executive-metrics.proposed-planning-recommendations.open.status" : shape === "BRANCH" ? "executive-metrics.proposed-planning-recommendations.open.branch" : "executive-metrics.proposed-planning-recommendations.open.month";
    if (id === "capacity-feasible-recommendations") return enforced
        ? shape === "STATUS" ? "executive-metrics.capacity-feasible-recommendations.enforced.status" : shape === "BRANCH" ? "executive-metrics.capacity-feasible-recommendations.enforced.branch" : "executive-metrics.capacity-feasible-recommendations.enforced.month"
        : shape === "STATUS" ? "executive-metrics.capacity-feasible-recommendations.open.status" : shape === "BRANCH" ? "executive-metrics.capacity-feasible-recommendations.open.branch" : "executive-metrics.capacity-feasible-recommendations.open.month";
    return null;
}
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    await requireManufacturingPurchasedRead(sourceDb,a,{module:"planning",capabilities:["planning.basic"]});
    const enforced = await manufacturingPackageEnforcementMode() === "enforced";
    const spec = specs[id];
    const kind = execMetricKind(id, breakdown, enforced);
    if (!kind) throw new ApiError(422, 'PLANNING_READ_PLAN_INVALID', 'Review the Planning owner read plan.');
    const values: unknown[] = [...(enforced ? [a.departmentId, a.assignmentId, a.userId, a.role] : []), a.companyId, a.branchId, a.branchId, f.from, f.to];
    const plan = await nativePlanningPlan(kind, values);
    if (!plan.rows) throw new ApiError(502, 'NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 'The native Planning plan response was invalid.');
    const raw = plan.rows as unknown as RawMetricRow[];
    return { raw, referenceAtOverride: null, source: async (group, reported) => {await requireManufacturingPurchasedRead(sourceDb,a,{module:"planning",capabilities:["planning.basic"]});return nativeMetricSources(a, { metric: id, owner: "planning", kind: kind, values: [...plan.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
