import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativeInventoryReadPlan } from './native-inventory-read';
/** Executive metric reads are native owner plans (11 census statements:
 * inventory ignores breakdown; available-stock and inventory-shortages
 * collapse to product/warehouse/default; inventory-movements collapses
 * to movement-type/warehouse/unit/default). Dispatch is exact: a kind is
 * selected only from the retired ternary collapses, so every rendered
 * label/group matches a registered statement byte-for-byte. The planned
 * SQL text and values are handed to `nativeMetricSources` unchanged for
 * the source drilldown, as the retired builder composed them. */
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    if (id === "inventory") {
        kind = 'inventory_rd_executive_metric_inventory';
        values = [a.companyId];
    }
    if (id === "available-stock") {
        kind = breakdown === "product" ? 'inventory_rd_executive_metric_available_stock_product'
            : breakdown === "warehouse" ? 'inventory_rd_executive_metric_available_stock_warehouse'
                : 'inventory_rd_executive_metric_available_stock_default';
        values = [a.companyId, a.branchId, a.branchId];
    }
    if (id === "inventory-shortages") {
        kind = breakdown === "warehouse" ? 'inventory_rd_executive_metric_shortages_warehouse'
            : breakdown === "product" ? 'inventory_rd_executive_metric_shortages_product'
                : 'inventory_rd_executive_metric_shortages_default';
        values = [a.companyId, a.branchId, a.branchId];
    }
    if (id === "inventory-movements") {
        kind = breakdown === "movement-type" ? 'inventory_rd_executive_metric_movements_movement_type'
            : breakdown === "warehouse" ? 'inventory_rd_executive_metric_movements_warehouse'
                : breakdown === "unit" ? 'inventory_rd_executive_metric_movements_unit'
                    : 'inventory_rd_executive_metric_movements_default';
        values = [a.companyId, a.branchId, a.branchId, f.from, f.to];
    }
    const planned = await nativeInventoryReadPlan(kind, values, sourceDb);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "inventory", kind: kind, values: [...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
