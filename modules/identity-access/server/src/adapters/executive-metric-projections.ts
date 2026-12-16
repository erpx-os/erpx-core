import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { planIdentityControlRead } from './native-control-read-plan';
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    if (id === "active-assignments") {
        kind = a.departmentId
            ? breakdown === "branch" ? "pc_exec_active_metric_branch_department"
                : breakdown === "department" ? "pc_exec_active_metric_department_department"
                    : breakdown === "status" ? "pc_exec_active_metric_status_department"
                        : "pc_exec_active_metric_default_department"
            : a.branchId
                ? breakdown === "branch" ? "pc_exec_active_metric_branch_branch"
                    : breakdown === "department" ? "pc_exec_active_metric_department_branch"
                        : breakdown === "status" ? "pc_exec_active_metric_status_branch"
                            : "pc_exec_active_metric_default_branch"
                : breakdown === "branch" ? "pc_exec_active_metric_branch_holding"
                    : breakdown === "department" ? "pc_exec_active_metric_department_holding"
                        : breakdown === "status" ? "pc_exec_active_metric_status_holding"
                            : "pc_exec_active_metric_default_holding";
        const now = Date.now();
        values = [a.companyId, now, now, now, ...(a.departmentId ? [a.branchId, a.departmentId] : a.branchId ? [a.branchId, a.branchId] : [])];
    }
    if (id === "pending-access-reviews") {
        kind = a.departmentId
            ? breakdown === "branch" ? "pc_exec_pending_metric_branch_department"
                : breakdown === "department" ? "pc_exec_pending_metric_department_department"
                    : breakdown === "status" ? "pc_exec_pending_metric_status_department"
                        : "pc_exec_pending_metric_default_department"
            : a.branchId
                ? breakdown === "branch" ? "pc_exec_pending_metric_branch_branch"
                    : breakdown === "department" ? "pc_exec_pending_metric_department_branch"
                        : breakdown === "status" ? "pc_exec_pending_metric_status_branch"
                            : "pc_exec_pending_metric_default_branch"
                : breakdown === "branch" ? "pc_exec_pending_metric_branch_holding"
                    : breakdown === "department" ? "pc_exec_pending_metric_department_holding"
                        : breakdown === "status" ? "pc_exec_pending_metric_status_holding"
                            : "pc_exec_pending_metric_default_holding";
        values = [a.companyId, ...(a.departmentId ? [a.branchId, a.departmentId] : a.branchId ? [a.branchId, a.branchId] : [])];
    }
    const planned = await planIdentityControlRead(kind, values);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "identity_access", kind: kind, values: [...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
