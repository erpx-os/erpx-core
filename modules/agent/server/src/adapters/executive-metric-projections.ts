import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { nativeAgentReadPlan } from './native-agent-read';
/** Census dispatch (misc12): every breakdown collapses to the approved-version
 * projection or to invocation status/month; the owner registry holds both
 * exact statements and values stay in the retired order. */
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    if (id === "approved-agent-versions") {
        kind = 'ag_rd_exec_metric_approved_versions';
        values = [a.companyId];
    }
    if (id === "agent-invocation-outcomes") {
        kind = breakdown === "status" ? 'ag_rd_exec_metric_invocation_status' : 'ag_rd_exec_metric_invocation_month';
        values = [a.companyId, Date.parse(f.from), Date.parse(f.to) + 86400000];
    }
    const planned = await nativeAgentReadPlan(kind, values);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "agent", kind: kind, values: [...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
