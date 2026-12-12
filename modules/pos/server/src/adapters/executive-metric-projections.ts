import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { requirePosMetricPurchase } from "@erpx/pos-server/adapters/metric-purchases";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativePosExecutiveMetricPlan } from './native-pos-core-statement';
/** Executive metric reads are native owner plans (8 census statements in
 * `read_tail_r34_reads`: per metric, the collapsed breakdown labels — pos-sales
 * status/branch/month, net-pos-sales branch/month, pos-payment-mix
 * branch/month/default). Dispatch is exact: a kind is selected only from the
 * retired ternary collapses, so every rendered label matches a registered
 * statement byte-for-byte. The planned SQL text and values are handed to
 * `nativeMetricSources` unchanged for the source drilldown, as the retired
 * builder composed them. */

export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    await requirePosMetricPurchase(sourceDb, a, id);
    const spec = specs[id];
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    if (id === "pos-sales") {
        kind = breakdown === "status" ? "pos_read_exec_metric_pos_sales_status" : breakdown === "branch" ? "pos_read_exec_metric_pos_sales_branch" : "pos_read_exec_metric_pos_sales_month";
        values = [a.companyId, a.branchId, a.branchId, f.currency, f.from, f.to];
    }
    if (id === "net-pos-sales") {
        kind = breakdown === "branch" ? "pos_read_exec_metric_net_pos_sales_branch" : "pos_read_exec_metric_net_pos_sales_month";
        values = [a.companyId, a.branchId, a.branchId, f.currency, f.from, f.to, a.companyId, a.branchId, a.branchId, f.currency, f.from, f.to];
    }
    if (id === "pos-payment-mix") {
        kind = breakdown === "branch" ? "pos_read_exec_metric_pos_payment_mix_branch" : breakdown === "month" ? "pos_read_exec_metric_pos_payment_mix_month" : "pos_read_exec_metric_pos_payment_mix_default";
        values = [a.companyId, a.branchId, a.branchId, f.currency, f.from, f.to];
    }
    const planned = await nativePosExecutiveMetricPlan(a.companyId, kind, values);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: async (group, reported) => { await requirePosMetricPurchase(sourceDb, a, id); return nativeMetricSources(a, { metric: id, owner: "pos", kind: kind, values: [...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }); }, watermarks: async () => [] };
}
