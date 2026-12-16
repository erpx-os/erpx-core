import { pendingHotelRoomChargeReversals } from "@erpx/pos-server/public/pms-day-control-facts";
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { hospitalityDayControls as control, type HospitalityDayControlRepository, type Count } from "@erpx/pms-server/application/hospitality-day-controls";
import { pmsDayControlPosFacts } from "@erpx/pos-server/public/pms-day-control-facts";
import { pmsDayControlFinanceFacts } from "@erpx/finance-server/public/pms-day-control-facts";
import { nativePmsReadFirst } from "./native-pms-read";
function repository(db: SqlDatabase): HospitalityDayControlRepository {
    const pos = pmsDayControlPosFacts(db), finance = pmsDayControlFinanceFacts(db);
    return {
        openShifts: facts => pos.openShifts(facts),
        unreviewedVariances: facts => pos.unreviewedVariances(facts),
        openBills: facts => pos.openBills(facts),
        pendingPayments: facts => pos.pendingPayments(facts),
        pendingHotelTransfers: (facts: {
            companyId: string;
            propertyId: string;
            businessDate: string;
        }) => nativePmsReadFirst<Count>('pms_rd_pending_hotel_transfers', [facts.companyId, facts.propertyId, facts.businessDate], db).then(row => Number(row?.n ?? 0)),
        pendingChargeCorrections: (facts: {
            companyId: string;
            propertyId: string;
        }) => nativePmsReadFirst<Count>('pms_rd_charge_correction_pending_count', [facts.companyId, facts.propertyId], db).then(async row => Number(row?.n ?? 0) + await pendingHotelRoomChargeReversals(db,facts.companyId,facts.propertyId)),
        property: (facts: {
            propertyId: string;
            companyId: string;
        }) => nativePmsReadFirst<{ config_json: string }>('pms_rd_property_config', [facts.propertyId, facts.companyId], db),
        unpostedBookingReceipts: (facts: {
            propertyId: string;
            companyId: string;
            timezone: string;
            businessDate: string;
        }) => nativePmsReadFirst<Count>('pms_rd_unposted_booking_receipts', [facts.propertyId, facts.companyId, facts.timezone, facts.businessDate], db).then(row => Number(row?.n ?? 0)),
        failedBookingRefunds: (facts: {
            propertyId: string;
            companyId: string;
            timezone: string;
            businessDate: string;
        }) => nativePmsReadFirst<Count>('pms_rd_failed_booking_refunds', [facts.propertyId, facts.companyId, facts.timezone, facts.businessDate], db).then(row => Number(row?.n ?? 0)),
        unpostedCounterReceipts: (facts: {
            propertyId: string;
            companyId: string;
            timezone: string;
            businessDate: string;
        }) => nativePmsReadFirst<Count>('pms_rd_unposted_counter_receipts', [facts.propertyId, facts.companyId, facts.timezone, facts.businessDate], db).then(row => Number(row?.n ?? 0)),
        failedCounterRefunds: (facts: {
            propertyId: string;
            companyId: string;
            timezone: string;
            businessDate: string;
        }) => nativePmsReadFirst<Count>('pms_rd_failed_counter_refunds', [facts.propertyId, facts.companyId, facts.timezone, facts.businessDate], db).then(row => Number(row?.n ?? 0)),
        unresolvedRefunds: facts => pos.unresolvedRefunds(facts),
        failedJobs: facts => pos.failedJobs(facts),
        missingRoomCharges: facts => pos.missingRoomCharges(facts),
        missingDirectInvoices: facts => finance.missingDirectInvoices(facts),
        unmatchedVerifiedTransfers: facts => finance.unmatchedVerifiedTransfers(facts),
        unmatchedVerifiedHotelTransfers: facts => finance.unmatchedVerifiedHotelTransfers(facts),
        totals: facts => pos.totals(facts),
        stockMoves: facts => pos.stockMoves(facts),
        stockLedger: facts => finance.stockLedger(facts),
        unbalancedJournals: facts => finance.unbalancedJournals(facts)
    };
}
export function hospitalityDayControls(db: SqlDatabase, companyId: string, branchId: string, propertyId: string, businessDate: string) { return control(repository(db), companyId, branchId, propertyId, businessDate); }
