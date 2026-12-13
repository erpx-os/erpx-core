import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeC360TimelineMetricStatement } from "@erpx/customer-360-server/public/native-customer-360-read";
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { nativeCommerceReadAll, NativeCommerceReadError } from './native-commerce-read';
/** Census dispatch (commerce-ten-census-r2 + comfix-census): breakdown
 * collapses exactly as the branches below. sales-fulfillment-rate,
 * sales/purchase-orders, cancellations, cancellation-value and open-po are
 * registered commerce kinds (binds only cross this file; the SQL text lives
 * in `native_commerce_read_sql.rs`). recent-customer-activity is planned by
 * the Customer 360 dynamic timeline-metric planner: the
 * `customerTimelineEvents` union varies with service/finance/legal/support
 * visibility plus the DB support-policy axis, so the five flags and the
 * support-policy bindings are computed inside the C360 owner
 * (`nativeC360TimelineMetricStatement` -> `timelineScope` +
 * `timelinePurchasedSupport`) and Commerce composes that owner statement
 * instead of re-deriving the union — fragment/composition, no second copy
 * of the federation. Any other id has no plan and fails closed with the
 * bridge unavailable error. */
function execMetricKind(id: MetricId, breakdown: Breakdown) {
    if (id === "sales-fulfillment-rate") return breakdown === "month" ? "commerce_rd_exec_metric_sales_fulfillment_rate_month" : breakdown === "status" ? "commerce_rd_exec_metric_sales_fulfillment_rate_status" : breakdown === "branch" ? "commerce_rd_exec_metric_sales_fulfillment_rate_branch" : "commerce_rd_exec_metric_sales_fulfillment_rate_default";
    if (id === "sales-orders" || id === "purchase-orders") return breakdown === "status" ? "commerce_rd_exec_metric_sales_purchase_orders_status" : breakdown === "branch" ? "commerce_rd_exec_metric_sales_purchase_orders_branch" : "commerce_rd_exec_metric_sales_purchase_orders_default";
    if (id === "sales-cancellations") return breakdown === "branch" ? "commerce_rd_exec_metric_sales_cancellations_branch" : breakdown === "month" ? "commerce_rd_exec_metric_sales_cancellations_month" : "commerce_rd_exec_metric_sales_cancellations_default";
    if (id === "sales-cancellation-value") return breakdown === "branch" ? "commerce_rd_exec_metric_sales_cancellation_value_branch" : breakdown === "month" ? "commerce_rd_exec_metric_sales_cancellation_value_month" : "commerce_rd_exec_metric_sales_cancellation_value_default";
    if (id === "open-po-receipts") return breakdown === "status" ? "commerce_rd_exec_metric_open_po_receipts_status" : breakdown === "branch" ? "commerce_rd_exec_metric_open_po_receipts_branch" : breakdown === "month" ? "commerce_rd_exec_metric_open_po_receipts_month" : "commerce_rd_exec_metric_open_po_receipts_default";
    return null;
}
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id], scopeArgs = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];
    let values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    // Bind order mirrors the registered Rust kinds exactly (scope x5 first):
    // fulfillment scope+from,to; orders scope+kind,currency,from,to;
    // cancellations scope+from_ms,to_ms; cancellation-value
    // scope+currency,from_ms,to_ms; open-po scope+from,to.
    if (id === "sales-fulfillment-rate") {
        values = [...scopeArgs, f.from, f.to];
    }
    if (id === "sales-cancellations") {
        values = [...scopeArgs, Date.parse(f.from), Date.parse(f.to) + 86400000];
    }
    if (id === "sales-cancellation-value") {
        values = [...scopeArgs, f.currency, Date.parse(f.from), Date.parse(f.to) + 86400000];
    }
    if (id === "sales-orders" || id === "purchase-orders") {
        values = [...scopeArgs, id === "sales-orders" ? "sales" : "purchase", f.currency, f.from, f.to];
    }
    if (id === "open-po-receipts") {
        values = [...scopeArgs, f.from, f.to];
    }
    const metricPlanned = id === "recent-customer-activity"
        ? await nativeC360TimelineMetricStatement(a, sourceDb, breakdown === "month", Date.parse(f.from), Date.parse(f.to) + 86400000)
        : null;
    const kind = execMetricKind(id, breakdown);
    // Commerce-owned kinds execute natively through the read-execute route
    // (typed kind + binds only, executed in Rust); only the Customer 360
    // timeline statement, planned by its owner, still executes as a
    // caller-unit plan. The dispatcher passes a plain read database (no
    // open write unit), so pool execution sees the same committed rows.
    // Fail closed (bridge unavailable shape): the executive dispatcher
    // routes only the seven commerce-owned ids here, every one of which
    // resolves above (registered kinds or the Customer 360 planner), so no
    // production caller can reach an unplanned statement.
    if (!kind && !metricPlanned) throw new NativeCommerceReadError('COMMERCE_READ_UNAVAILABLE', 503, 'The native Commerce read service is unavailable.');
    const raw = kind ? await nativeCommerceReadAll<RawMetricRow>(kind, values, sourceDb) : (await executeNativeAll<RawMetricRow>(sourceDb, metricPlanned!)).results;
    const boundValues = kind ? values : metricPlanned!.values;
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "commerce", kind: kind ?? (breakdown === "month" ? 'c360_rd_timeline_metric_month' : 'c360_rd_timeline_metric_source'), values: [...boundValues], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
