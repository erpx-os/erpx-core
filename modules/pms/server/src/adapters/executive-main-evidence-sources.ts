import "server-only";
import { pmsMetricHistoryAccess } from "@erpx/pms-server/adapters/metric-purchases";
import { type Filters } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { hotelOccupancyMetric, HotelRoomRevenueMetric, HotelOccupancyEvidenceRow, HotelGuestAccountBalanceEvidenceRow, HotelNightAuditBlockerEvidenceRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
import { nativePmsReadAll, nativePmsReadFirst } from "./native-pms-read";

type HotelMetric = typeof hotelOccupancyMetric | HotelRoomRevenueMetric;

async function hotelOccupancySearchRows(db: SqlDatabase, actor: WorkContext, filters: Filters, metric: HotelMetric, query: string, cursor: { businessDate: string; id: string } | undefined, limit: number): Promise<HotelOccupancyEvidenceRow[]> {
    const currency = metric !== hotelOccupancyMetric;
    const kind = currency
        ? query ? cursor ? 'pms_rd_exec_evidence_hotel_occupancy_search_currency_query_cursor' : 'pms_rd_exec_evidence_hotel_occupancy_search_currency_query'
            : cursor ? 'pms_rd_exec_evidence_hotel_occupancy_search_currency_cursor' : 'pms_rd_exec_evidence_hotel_occupancy_search_currency'
        : query ? cursor ? 'pms_rd_exec_evidence_hotel_occupancy_search_query_cursor' : 'pms_rd_exec_evidence_hotel_occupancy_search_query'
            : cursor ? 'pms_rd_exec_evidence_hotel_occupancy_search_cursor' : 'pms_rd_exec_evidence_hotel_occupancy_search';
    const values: unknown[] = [actor.companyId, actor.branchId, actor.branchId, filters.from, filters.to,
        ...(currency ? [filters.currency] : []),
        ...(query ? [query] : []),
        ...(cursor ? [cursor.businessDate, cursor.id] : []),
        limit + 1];
    return (await nativePmsReadAll<HotelOccupancyEvidenceRow>(kind, values, db)).results;
}
async function hotelOccupancyReadRow(db: SqlDatabase, actor: WorkContext, filters: Filters, metric: HotelMetric, recordId: string): Promise<HotelOccupancyEvidenceRow | null> {
    const currency = metric !== hotelOccupancyMetric;
    const kind = currency ? 'pms_rd_exec_evidence_hotel_occupancy_read_currency' : 'pms_rd_exec_evidence_hotel_occupancy_read';
    const values: unknown[] = [actor.companyId, actor.branchId, actor.branchId, filters.from, filters.to,
        ...(currency ? [filters.currency] : []),
        recordId, 1];
    return nativePmsReadFirst<HotelOccupancyEvidenceRow>(kind, values, db);
}
async function hotelGuestAccountBalanceSearchRows(db: SqlDatabase, actor: WorkContext, filters: Filters, query: string, cursor: { propertyId: string; id: string } | undefined, limit: number): Promise<HotelGuestAccountBalanceEvidenceRow[]> {
    const kind = query ? cursor ? 'pms_rd_exec_evidence_hotel_guest_account_balance_search_query_cursor' : 'pms_rd_exec_evidence_hotel_guest_account_balance_search_query'
        : cursor ? 'pms_rd_exec_evidence_hotel_guest_account_balance_search_cursor' : 'pms_rd_exec_evidence_hotel_guest_account_balance_search';
    const values: unknown[] = [actor.companyId, actor.branchId, actor.branchId, filters.currency,
        ...(query ? [query] : []),
        ...(cursor ? [cursor.propertyId, cursor.id] : []),
        limit + 1];
    return (await nativePmsReadAll<HotelGuestAccountBalanceEvidenceRow>(kind, values, db)).results;
}
async function hotelGuestAccountBalanceReadRow(db: SqlDatabase, actor: WorkContext, filters: Filters, recordId: string): Promise<HotelGuestAccountBalanceEvidenceRow | null> {
    return nativePmsReadFirst<HotelGuestAccountBalanceEvidenceRow>('pms_rd_exec_evidence_hotel_guest_account_balance_read', [actor.companyId, actor.branchId, actor.branchId, filters.currency, recordId, 1], db);
}
async function hotelNightAuditBlockerSearchRows(db: SqlDatabase, actor: WorkContext, filters: Filters, query: string, cursor: { businessDate: string; id: string } | undefined, limit: number): Promise<HotelNightAuditBlockerEvidenceRow[]> {
    const kind = query ? cursor ? 'pms_rd_exec_evidence_hotel_night_audit_blockers_search_query_cursor' : 'pms_rd_exec_evidence_hotel_night_audit_blockers_search_query'
        : cursor ? 'pms_rd_exec_evidence_hotel_night_audit_blockers_search_cursor' : 'pms_rd_exec_evidence_hotel_night_audit_blockers_search';
    const values: unknown[] = [actor.companyId, actor.branchId, actor.branchId, filters.from, filters.to,
        ...(query ? [query] : []),
        ...(cursor ? [cursor.businessDate, cursor.id] : []),
        limit + 1];
    return (await nativePmsReadAll<HotelNightAuditBlockerEvidenceRow>(kind, values, db)).results;
}
async function hotelNightAuditBlockerReadRow(db: SqlDatabase, actor: WorkContext, filters: Filters, recordId: string): Promise<HotelNightAuditBlockerEvidenceRow | null> {
    return nativePmsReadFirst<HotelNightAuditBlockerEvidenceRow>('pms_rd_exec_evidence_hotel_night_audit_blockers_read', [actor.companyId, actor.branchId, actor.branchId, filters.from, filters.to, recordId, 1], db);
}

export function executiveMainEvidenceSources(db: SqlDatabase) {
    return {
        async factsSearchHotelOccupancyEvidence(actor: WorkContext, input: {
            filters: { from: string; to: string; currency: string };
            query: string;
            limit: number;
            metric: "hotel-occupancy" | "hotel-adr" | "hotel-revpar";
            cursor?: string | undefined;
        }, cursor: { businessDate: string; id: string } | null): Promise<{ rows: HotelOccupancyEvidenceRow[] }> {
            if (!(await pmsMetricHistoryAccess(db, actor))[input.metric]) return { rows: [] };
            const rows = await hotelOccupancySearchRows(db, actor, input.filters, input.metric, input.query, cursor ?? undefined, input.limit);
            return { rows };
        },
        async factsHotelNightRoomRevenue(propertyId: string, actor: WorkContext, businessDate: string): Promise<{ revenue_minor: string; invalid_revenue_count: string } | null> {
            if (!(await pmsMetricHistoryAccess(db, actor))["hotel-adr"]) return null;
            return nativePmsReadFirst<{ revenue_minor: string; invalid_revenue_count: string }>('pms_rd_executive_night_room_revenue', [propertyId, actor.companyId, actor.branchId, actor.branchId, businessDate], db);
        },
        async factsReadHotelOccupancyEvidence(actor: WorkContext, filters: { from: string; to: string; currency: string }, metric: "hotel-occupancy" | "hotel-adr" | "hotel-revpar", recordId: string): Promise<{ row: HotelOccupancyEvidenceRow | null }> {
            if (!(await pmsMetricHistoryAccess(db, actor))[metric]) return { row: null };
            const row = await hotelOccupancyReadRow(db, actor, filters, metric, recordId);
            return { row };
        },
        async factsSearchHotelGuestAccountBalanceEvidence(actor: WorkContext, input: {
            filters: { from: string; to: string; currency: string };
            query: string;
            limit: number;
            metric: "hotel-guest-account-balance";
            cursor?: string | undefined;
        }, cursor: { propertyId: string; id: string } | null): Promise<{ rows: HotelGuestAccountBalanceEvidenceRow[] }> {
            if (!(await pmsMetricHistoryAccess(db, actor))["hotel-guest-account-balance"]) return { rows: [] };
            const rows = await hotelGuestAccountBalanceSearchRows(db, actor, input.filters, input.query, cursor ?? undefined, input.limit);
            return { rows };
        },
        async factsReadHotelGuestAccountBalanceEvidence(actor: WorkContext, filters: { from: string; to: string; currency: string }, recordId: string): Promise<{ row: HotelGuestAccountBalanceEvidenceRow | null }> {
            if (!(await pmsMetricHistoryAccess(db, actor))["hotel-guest-account-balance"]) return { row: null };
            const row = await hotelGuestAccountBalanceReadRow(db, actor, filters, recordId);
            return { row };
        },
        async factsSearchHotelNightAuditBlockerEvidence(actor: WorkContext, input: {
            filters: { from: string; to: string; currency: string };
            query: string;
            limit: number;
            metric: "hotel-night-audit-blockers";
            cursor?: string | undefined;
        }, cursor: { businessDate: string; id: string } | null): Promise<{ rows: HotelNightAuditBlockerEvidenceRow[] }> {
            if (!(await pmsMetricHistoryAccess(db, actor))["hotel-night-audit-blockers"]) return { rows: [] };
            const rows = await hotelNightAuditBlockerSearchRows(db, actor, input.filters, input.query, cursor ?? undefined, input.limit);
            return { rows };
        },
        async factsReadHotelNightAuditBlockerEvidence(actor: WorkContext, filters: { from: string; to: string; currency: string }, recordId: string): Promise<{ row: HotelNightAuditBlockerEvidenceRow | null }> {
            if (!(await pmsMetricHistoryAccess(db, actor))["hotel-night-audit-blockers"]) return { row: null };
            const row = await hotelNightAuditBlockerReadRow(db, actor, filters, recordId);
            return { row };
        },
    };
}
