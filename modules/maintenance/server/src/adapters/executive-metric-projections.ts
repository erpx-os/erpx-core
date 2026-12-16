import {assetMetricSource} from "@erpx/assets-server/public/metric-purchases";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { maintenancePlan } from './finance-record-sources';
/** Native executive metric projection. The owner registry resolves each closed
 * (metric, source-mode, collapsed-breakdown) kind to the exact statement the
 * retired TypeScript composition rendered; this module composes no SQL. The
 * breakdown dispatch collapses every Breakdown value except branch/department
 * (and asset for downtime) onto the default label, so an unhandled metric or
 * source shape plans kind '' and fails closed in the plan transport. */
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id], scopeArgs = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];
    const source=await assetMetricSource(sourceDb,a,id);
    const referenceAtOverride: number | null = null;
    let kind = '', values: unknown[] = [];
    if (id === "open-work-orders" || id === "blocked-maintenance") {
        kind = id === "open-work-orders"
            ? source.args.length === 3
                ? breakdown === "branch" ? "maintenance_rd_exec_metric_open_work_orders_enforced_branch"
                    : breakdown === "department" ? "maintenance_rd_exec_metric_open_work_orders_enforced_department"
                        : "maintenance_rd_exec_metric_open_work_orders_enforced_default"
                : source.args.length === 0
                    ? breakdown === "branch" ? "maintenance_rd_exec_metric_open_work_orders_open_branch"
                        : breakdown === "department" ? "maintenance_rd_exec_metric_open_work_orders_open_department"
                            : "maintenance_rd_exec_metric_open_work_orders_open_default"
                    : ''
            : source.args.length === 3
                ? breakdown === "branch" ? "maintenance_rd_exec_metric_blocked_maintenance_enforced_branch"
                    : breakdown === "department" ? "maintenance_rd_exec_metric_blocked_maintenance_enforced_department"
                        : "maintenance_rd_exec_metric_blocked_maintenance_enforced_default"
                : source.args.length === 0
                    ? breakdown === "branch" ? "maintenance_rd_exec_metric_blocked_maintenance_open_branch"
                        : breakdown === "department" ? "maintenance_rd_exec_metric_blocked_maintenance_open_department"
                            : "maintenance_rd_exec_metric_blocked_maintenance_open_default"
                    : '';
        values = [...source.args,...scopeArgs];
    }
    if (id === "asset-downtime") {
        const from = Date.parse(`${f.from}T00:00:00.000Z`), to = Date.parse(f.to) + 86400000;
        kind = source.args.length === 3
            ? breakdown === "asset" ? "maintenance_rd_exec_metric_asset_downtime_enforced_asset"
                : breakdown === "branch" ? "maintenance_rd_exec_metric_asset_downtime_enforced_branch"
                    : breakdown === "department" ? "maintenance_rd_exec_metric_asset_downtime_enforced_department"
                        : "maintenance_rd_exec_metric_asset_downtime_enforced_default"
            : source.args.length === 0
                ? breakdown === "asset" ? "maintenance_rd_exec_metric_asset_downtime_open_asset"
                    : breakdown === "branch" ? "maintenance_rd_exec_metric_asset_downtime_open_branch"
                        : breakdown === "department" ? "maintenance_rd_exec_metric_asset_downtime_open_department"
                            : "maintenance_rd_exec_metric_asset_downtime_open_default"
                : '';
        values = [from, to,...source.args, ...scopeArgs, to, from];
    }
    const planned = await maintenancePlan(kind, values, 'read', a);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: async (group, reported) => {await assetMetricSource(sourceDb,a,id);return nativeMetricSources(a, { metric: id, owner: "maintenance", kind: kind, values: [...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
