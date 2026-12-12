import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import {nativeProcurementReadPlan} from './native-procurement-read';
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    let values: unknown[] = [], kind = '';
    const referenceAtOverride: number | null = null;
    if (id === "invoice-match-exceptions") {
        kind = breakdown === "status" ? 'procurement_rd_exec_metric_invoice_match_exceptions_status' : breakdown === "branch" ? 'procurement_rd_exec_metric_invoice_match_exceptions_branch' : breakdown === "month" ? 'procurement_rd_exec_metric_invoice_match_exceptions_month' : 'procurement_rd_exec_metric_invoice_match_exceptions_default';
        values = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, f.from, f.to, f.currency];
    }
    let plannedValues = values, raw: RawMetricRow[];
    if (kind) {
        const planned = await nativeProcurementReadPlan(kind, values);
        raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
        plannedValues = [...planned.values];
    } else {
        // Fail closed: the executive dispatcher routes only
        // `invoice-match-exceptions` to this owner (metricOwner in
        // platform/runtime executive metrics; sole importer), so no other
        // id has a statement here. Mirrors the native Procurement bridge
        // unavailable shape (native-procurement-read.ts) instead of
        // preparing the empty string.
        throw new ApiError(503, 'PROCUREMENT_NATIVE_READ_UNAVAILABLE', 'The native Procurement read service is unavailable.');
    }
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "procurement", kind: kind, values: plannedValues, selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
