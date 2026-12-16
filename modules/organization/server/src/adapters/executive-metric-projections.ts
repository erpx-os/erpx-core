import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativeOrgSql } from './native-organization-owner-write';
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    if (id === "active-organization-nodes") {
        kind = breakdown === "branch" ? 'exec_metric_active_organization_nodes_branch' : 'exec_metric_active_organization_nodes_kind';
        values = [a.companyId, a.branchId, a.branchId, a.branchId, a.departmentId, a.departmentId];
    }
    if (id === "pending-structure-changes") {
        kind = breakdown === "branch" ? 'exec_metric_pending_structure_changes_branch' : 'exec_metric_pending_structure_changes_kind';
        values = [a.companyId, a.branchId, a.branchId];
    }
    const planned = await nativeOrgSql(a.companyId, kind, values);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, { sql: planned.query, values: planned.args })).results;
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "organization", kind: kind, values: [...planned.args], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
