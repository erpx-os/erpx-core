import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { executeBrandMetric } from './native-brand-read-ports';
export async function readExecutiveMetricProjection(_sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    void _sourceDb;
    const spec = specs[id];
    const updates = id === "brand-profile-updates";
    const kind = updates ? (breakdown === "branch" ? "brand_rd_metric_updates_branch" : "brand_rd_metric_updates_month") : (breakdown === "branch" ? "brand_rd_metric_profiles_branch" : "brand_rd_metric_profiles_label");
    const values: unknown[] = [a.companyId, a.branchId, a.branchId, ...(updates ? [Date.parse(f.from), Date.parse(f.to) + 86400000] : [])];
    const raw = await executeBrandMetric(kind, a, { ...(a.branchId ? { branchId: a.branchId } : {}), ...(updates ? { from: Date.parse(f.from), toExclusive: Date.parse(f.to) + 86400000 } : {}) });
    return { raw, referenceAtOverride: null, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "brand", kind, values: [...values], selection: group, raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported }), watermarks: async () => [] };
}
