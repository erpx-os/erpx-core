import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { Count } from "@erpx/pms-server/public/hospitality-day-control-contracts";
import {nativeFinanceReadFirst} from './native-finance-read';
export function pmsDayControlFinanceFacts(db: SqlDatabase) {
    return {
                missingDirectInvoices: (facts: { propertyId: string; scope: [string,string]; businessDate: string; }) => nativeFinanceReadFirst<Count>('finance_rd_pms_day_missing_direct_invoices',[...facts.scope,facts.businessDate,facts.propertyId],db).then(row => Number(row?.n ?? 0)),
                unmatchedVerifiedTransfers: (facts: { propertyId: string; scope: [string,string]; businessDate: string; }) => nativeFinanceReadFirst<Count>('finance_rd_pms_day_unmatched_transfers',[...facts.scope,facts.businessDate,facts.propertyId],db).then(row => Number(row?.n ?? 0)),
                unmatchedVerifiedHotelTransfers: (facts: { companyId: string; propertyId: string; businessDate: string; }) => nativeFinanceReadFirst<Count>('finance_rd_pms_day_unmatched_hotel_transfers',[facts.companyId,facts.propertyId,facts.businessDate],db).then(row => Number(row?.n ?? 0)),
                stockLedger: (facts: { propertyId: string; companyId: string; businessDate: string; branchId: string; branchId2: string; }) => nativeFinanceReadFirst<Count>('finance_rd_pms_day_stock_ledger',[facts.companyId,facts.businessDate,facts.branchId,facts.branchId2,facts.propertyId],db),
        unbalancedJournals: (facts: {
            companyId: string;
            businessDate: string;
            branchId: string;
            propertyId: string;
        }) => nativeFinanceReadFirst<Count>('finance_rd_pms_day_unbalanced_journals',[facts.companyId,facts.businessDate,facts.propertyId,facts.branchId,facts.propertyId],db).then(row => Number(row?.n ?? 0))
    };
}
