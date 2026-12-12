import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import {
  nativeBillingExecutiveMetricProjection,
  type NativeLane38Context,
} from './native-lane-38/client';
/**
 * Native lane 38 cutover (wave 3). The Billing owner crate executes the
 * `billing_rd_exec_metric_*` statements and returns `{label, value}` rows;
 * this adapter only carries the caller's WorkContext and retains the kind /
 * values provenance for `source()`. `sourceDb` is retained for call-site
 * compatibility only: no statement is planned or executed on it and there is
 * no TypeScript fallback. Values keep the retired order (`now` sampled once
 * per call, exactly as before).
 */
export async function readExecutiveMetricProjection(_sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    void _sourceDb;
    const spec = specs[id];
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    let rawInput: Parameters<typeof nativeBillingExecutiveMetricProjection>[1] | undefined;
    if (id === "active-subscriptions") {
        kind = breakdown === "status" ? 'billing_rd_exec_metric_active_subscriptions_status' : breakdown === "plan" ? 'billing_rd_exec_metric_active_subscriptions_plan' : 'billing_rd_exec_metric_active_subscriptions_default';
        const now = Date.now();
        values = [a.holdingId, now, now, a.holdingId, now];
        rawInput = { metricId: id, breakdown, now };
    }
    if (id === "overdue-invoices") {
        kind = breakdown === "month" ? 'billing_rd_exec_metric_overdue_invoices_month' : breakdown === "status" ? 'billing_rd_exec_metric_overdue_invoices_status' : 'billing_rd_exec_metric_overdue_invoices_default';
        const now = Date.now();
        const fromMs = Date.parse(f.from);
        const toExclusiveMs = Date.parse(f.to) + 86400000;
        values = [a.holdingId, fromMs, toExclusiveMs, now];
        rawInput = { metricId: id, breakdown, fromMs, toExclusiveMs, now };
    }
    const context: NativeLane38Context = {
        holdingId: a.holdingId,
        holdingSlug: a.holdingSlug,
        ...(a.companyId === undefined ? {} : { companyId: a.companyId }),
    };
    const raw: RawMetricRow[] = rawInput
        ? await nativeBillingExecutiveMetricProjection(context, rawInput)
        : await nativeBillingExecutiveMetricProjection(context, {
            metricId: id as "active-subscriptions" | "overdue-invoices",
            breakdown,
            now: Date.now(),
        });
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "billing", kind: kind, values: [...values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
