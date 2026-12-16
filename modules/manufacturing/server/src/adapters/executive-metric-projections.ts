import {manufacturingMetricSource} from "@erpx/manufacturing-server/public/metric-purchases";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import {nativeManufacturingReadAll, type NativeManufacturingReadScope} from './native-manufacturing-read';
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const source=await manufacturingMetricSource(sourceDb,a,id);
    const spec = specs[id];
    let values: unknown[] = [];
    if (id === "completed-manufacturing-orders" || id === "manufacturing-orders-with-scrap") {
        values = [a.companyId, a.branchId, a.branchId, Date.parse(f.from), Date.parse(f.to) + 86400000];
    }
    if (id === "production-cost") {
        values = [f.currency, a.companyId, a.branchId, a.branchId, Date.parse(f.from), Date.parse(f.to) + 86400000];
    }
    values=[...source.args,...values];
    const enforced = source.args.length > 0;
    // The executive dispatcher routes exactly the three implemented ids here
    // (platform executive metrics metricOwner table); any other id fails
    // closed through the bridge's unknown-kind 503 instead of preparing ''.
    let kind = '';
    let planScope: NativeManufacturingReadScope = {};
    if (id === "completed-manufacturing-orders" || id === "manufacturing-orders-with-scrap") {
        const pair = id === "manufacturing-orders-with-scrap"
            ? (breakdown === "branch" ? ["metric-orders-branch-scrap", "metric-orders-branch-scrap-enforced"] : ["metric-orders-month-scrap", "metric-orders-month-scrap-enforced"])
            : (breakdown === "branch" ? ["metric-orders-branch", "metric-orders-branch-enforced"] : ["metric-orders-month", "metric-orders-month-enforced"]);
        kind = enforced ? pair[1] : pair[0];
        planScope = { ...(enforced ? { departmentId: a.departmentId ?? undefined, assignmentId: a.assignmentId, userId: a.userId, role: a.role } : {}), companyId: a.companyId, branchId: a.branchId ?? undefined, fromMs: Date.parse(f.from), toMs: Date.parse(f.to) + 86400000 };
    } else if (id === "production-cost") {
        const pair = breakdown === "month" ? ["metric-production-cost-month", "metric-production-cost-month-enforced"]
            : breakdown === "branch" ? ["metric-production-cost-branch", "metric-production-cost-branch-enforced"]
                : breakdown === "product" ? ["metric-production-cost-product", "metric-production-cost-product-enforced"]
                    : breakdown === "warehouse" ? ["metric-production-cost-warehouse", "metric-production-cost-warehouse-enforced"]
                        : ["metric-production-cost-total", "metric-production-cost-total-enforced"];
        kind = enforced ? pair[1] : pair[0];
        planScope = { ...(enforced ? { departmentId: a.departmentId ?? undefined, assignmentId: a.assignmentId, userId: a.userId, role: a.role } : {}), currency: f.currency, companyId: a.companyId, branchId: a.branchId ?? undefined, fromMs: Date.parse(f.from), toMs: Date.parse(f.to) + 86400000 };
    }
    const raw = (await nativeManufacturingReadAll<RawMetricRow>(kind, planScope, sourceDb)).results;
    return { raw, referenceAtOverride: null, source: async (group, reported) => {await manufacturingMetricSource(sourceDb,a,id);return nativeMetricSources(a, { metric: id, owner: "manufacturing", kind: kind, values: values, selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
