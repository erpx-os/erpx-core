import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import "server-only";
import { requirePmsMetricPurchase } from "@erpx/pms-server/adapters/metric-purchases";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativePmsReadAll } from "./native-pms-read";
function executiveMetricValues(a: WorkContext, id: MetricId, f: Filters): unknown[] {
    if (id === "hotel-rooms") return [a.companyId, a.branchId, a.branchId];
    if (id === "hotel-occupancy") return [a.companyId, a.branchId, a.branchId, f.from, f.to];
    if (id === "hotel-adr" || id === "hotel-revpar") return [a.companyId, a.branchId, a.branchId, f.currency, f.from, f.to, f.from, f.to];
    if (id === "hotel-guest-account-balance") return [a.companyId, a.branchId, a.branchId, f.currency];
    if (id === "hotel-night-audit-blockers") return [a.companyId, a.branchId, a.branchId, f.from, f.to];
    return [];
}

export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    await requirePmsMetricPurchase(sourceDb, a, id);
    const spec = specs[id];
    const referenceAtOverride: number | null = null;
    const values = executiveMetricValues(a, id, f);
    const kind = id === "hotel-rooms" ? 'pms_rd_exec_metric_hotel_rooms'
        : id === "hotel-occupancy" ? 'pms_rd_exec_metric_hotel_occupancy'
            : id === "hotel-adr" ? 'pms_rd_exec_metric_hotel_adr'
                : id === "hotel-revpar" ? 'pms_rd_exec_metric_hotel_revpar'
                    : id === "hotel-guest-account-balance" ? 'pms_rd_exec_metric_hotel_guest_account_balance'
                        : 'pms_rd_exec_metric_hotel_night_audit_blockers';
    const planValues = id === "hotel-rooms" ? values : [breakdown, ...values];
    const raw = (await nativePmsReadAll<RawMetricRow>(kind, planValues, sourceDb)).results;
    return { raw, referenceAtOverride, source: async (group, reported) => { await requirePmsMetricPurchase(sourceDb, a, id); return nativeMetricSources(a, { metric: id, owner: "pms", kind: kind, values: values, selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }); }, watermarks: async () => [] };
}
