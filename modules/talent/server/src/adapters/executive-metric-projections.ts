import { talentMetricHistoryAccessFromNative } from "./native-metric-gate";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import "server-only";
import { nativeTalentMetricRows } from "./native-talent-exec";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';

const metrics = { "open-requisitions": "recruit.positions", "application-stage-counts": "recruit.applications" } as const;

/**
 * Metric rows over the mounted native owner route on the Talent
 * evidence router. The axum owner runs the enforced/open gate witnesses
 * and the owner variant and returns the rows plus the retired plan
 * identity (`kind` and positional `values`) the drilldown consumer
 * forwards to the native metric-sources endpoint unchanged. No
 * statement is planned or executed here; the drilldown closure keeps
 * the retained history-gate recheck on the caller unit.
 */
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    if (!(id in metrics)) throw new ApiError(422, "METRIC_UNSUPPORTED", "This Recruitment metric has no owner source.");
    const spec = specs[id];
    const breakdownName = id === "open-requisitions"
        ? breakdown === "status" ? "status" : breakdown === "branch" ? "branch" : breakdown === "department" ? "department" : "default"
        : breakdown === "branch" ? "branch" : breakdown === "department" ? "department" : "default";
    const range = id === "application-stage-counts"
        ? { from: Date.parse(f.from), toExclusive: Date.parse(f.to) + 86400000 }
        : undefined;
    const { rows, kind, values } = await nativeTalentMetricRows(a, { metric: id, breakdown: breakdownName, range });
    const raw = rows as unknown as RawMetricRow[];
    const referenceAtOverride: number | null = null;
    return { raw, referenceAtOverride, source: async (group, reported) => { const history = await talentMetricHistoryAccessFromNative(sourceDb, a); if (!history[id as keyof typeof metrics]) throw new ApiError(403, "METRIC_SOURCE_UNAVAILABLE", "Recruitment history and current reviewer authority are required."); return nativeMetricSources(a, { metric: id, owner: "talent", kind: kind, values: values, selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }); }, watermarks: async () => [] };
}
