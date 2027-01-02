import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { socialPostScope } from "@erpx/collaboration-server/public/social-source-policy";
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativeOwnerReadPlan, type NativeOwnerPlan } from './native-owner-read';
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    if (id === "collaboration-thread-activity") {
        const scope = await socialPostScope(a);
        kind = breakdown === "month" ? 'executive_metric_collaboration_thread_activity_month' : 'executive_metric_collaboration_thread_activity_default';
        values = [...scope.bindings, Date.parse(f.from), Date.parse(f.to) + 86400000, `scope:${a.departmentId?'department':'branch'}:${a.assignmentId?1:0}`];
    }
    const planned: NativeOwnerPlan = kind ? await nativeOwnerReadPlan(a.companyId, kind, values.slice(0, -1), { runtimePredicate: String(values.at(-1)) }) : { sql: '', values: [] };
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "collaboration", kind: kind, values: [...values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
