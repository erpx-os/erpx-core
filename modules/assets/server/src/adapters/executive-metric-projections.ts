import {assetMetricSource} from "@erpx/assets-server/adapters/metric-purchases";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import {nativeAssetsPlan, type NativeAssetsReadScope} from "./native-assets-read";
/** Native executive metric projection. The owner registry resolves each closed
 * (metric, source-mode, collapsed-breakdown) kind to the exact statement the
 * retired TypeScript composition rendered; this module composes no SQL. The
 * retirements dispatch collapses every Breakdown value except branch and
 * month/default onto the retired-assets label, so an unhandled metric or
 * source shape plans kind '' and fails closed in the bridge. The retained
 * `assetMetricSource` authority gate still runs first, so unsupported ids and
 * unavailable history keep their exact errors. */
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    const source=await assetMetricSource(sourceDb,a,id);
    const referenceAtOverride: number | null = null;
    let kind = '';
    if (id === "active-assets" || id === "asset-condition-location") {
        kind = source.args.length === 3
            ? breakdown === "branch" ? "asset-exec-metric-in-service-enforced-branch"
                : breakdown === "department" ? "asset-exec-metric-in-service-enforced-department"
                    : "asset-exec-metric-in-service-enforced-default"
            : source.args.length === 0
                ? breakdown === "branch" ? "asset-exec-metric-in-service-open-branch"
                    : breakdown === "department" ? "asset-exec-metric-in-service-open-department"
                        : "asset-exec-metric-in-service-open-default"
                : '';
    }
    if (id === "asset-retirements") {
        kind = source.args.length === 3
            ? breakdown === "branch" ? "asset-exec-metric-retirements-enforced-branch"
                : breakdown === "month" || breakdown === "default" ? "asset-exec-metric-retirements-enforced-default"
                    : "asset-exec-metric-retirements-enforced-retired"
            : source.args.length === 0
                ? breakdown === "branch" ? "asset-exec-metric-retirements-open-branch"
                    : breakdown === "month" || breakdown === "default" ? "asset-exec-metric-retirements-open-default"
                        : "asset-exec-metric-retirements-open-retired"
                : '';
    }
    const scope: NativeAssetsReadScope = {
        companyId: a.companyId,
        branchId: a.branchId,
        departmentId: a.departmentId,
        ...(source.args.length === 3 ? { assignmentId: a.assignmentId, userId: a.userId, role: a.role } : {}),
        ...(id === "asset-retirements" ? { fromMs: Date.parse(f.from), toMs: Date.parse(f.to) + 86400000 } : {}),
    };
    const planned = await nativeAssetsPlan(kind, scope);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: async (group, reported) => {await assetMetricSource(sourceDb,a,id);return nativeMetricSources(a, { metric: id, owner: "assets", kind: kind, values: [...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
