import {requireFinanceMetricPurchase} from "@erpx/finance-server/adapters/source-purchases";
export {financeMetricHistoryAccess} from "@erpx/finance-server/adapters/source-purchases";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { nativeFinanceReadStatement } from "./native-finance-read";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    await requireFinanceMetricPurchase(sourceDb,a,id);
    const spec = specs[id];
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    if (["receivables", "payables", "invoiced-sales"].includes(id)) {
        const sales = id === "invoiced-sales";
        kind = sales
            ? breakdown === "month" || breakdown === "default" ? 'finance_rd_exec_metric_invoiced_sales_month' : 'finance_rd_exec_metric_invoiced_sales_status'
            : breakdown === "month" ? 'finance_rd_exec_metric_open_invoice_month' : 'finance_rd_exec_metric_open_invoice_status';
        values = [a.companyId, id === "payables" ? "payable" : "receivable", f.currency, f.from, f.to];
    }
    if (id === "cash-receipts") {
        kind = breakdown === "month" || breakdown === "default"
            ? 'finance_rd_exec_metric_cash_receipts_month'
            : 'finance_rd_exec_metric_cash_receipts_posted';
        values = [a.companyId, f.currency, Date.parse(f.from), Date.parse(f.to) + 86400000];
    }
    if (id === "close-blockers") {
        kind = breakdown === "month"
            ? 'finance_rd_exec_metric_close_blockers_month'
            : breakdown === "status" ? 'finance_rd_exec_metric_close_blockers_status' : 'finance_rd_exec_metric_close_blockers_open';
        values = [a.companyId, a.companyId, f.from, f.to];
    }
    if (id === "active-customers") {
        kind = 'finance_rd_exec_metric_active_customers';
        values = [a.companyId];
    }
    const planned = await nativeFinanceReadStatement(kind, values);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: async (group, reported) => {await requireFinanceMetricPurchase(sourceDb,a,id);return nativeMetricSources(a, { metric: id, owner: "finance", kind: kind, values: [...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
