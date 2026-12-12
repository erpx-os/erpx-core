import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativeOwnerExecute, nativeOwnerReadStatement, type OwnerReadStatement } from './native-owner-read';
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    let statement: OwnerReadStatement = { sql: '', values: [] }, plannedKind = '';
    const referenceAtOverride: number | null = null;
    if (id === "duplicate-reviews-pending") {
        plannedKind = 'customer_authority_rd_duplicate_reviews_pending';
        statement = await nativeOwnerReadStatement('customer_authority_rd_duplicate_reviews_pending', [a.companyId], a.holdingSlug);
    }
    if (id === "identity-change-events") {
        const kind = breakdown === "month" || breakdown === "default"
            ? 'customer_authority_rd_identity_change_events_month'
            : 'customer_authority_rd_identity_change_events_action';
        plannedKind = kind;
        statement = await nativeOwnerReadStatement(kind, [a.companyId, Date.parse(f.from), Date.parse(f.to) + 86400000], a.holdingSlug);
    }
    const values = [...statement.values];
    const raw = (await nativeOwnerExecute(statement, sourceDb).all<RawMetricRow>()).results;
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "customer_authority", kind: plannedKind, values: values, selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
