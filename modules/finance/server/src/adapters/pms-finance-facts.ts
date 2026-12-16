import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFinanceReadAll} from './native-finance-read';
export function pmsFinancialOverviewFacts(db: SqlDatabase) {
    return {
        ledger: (facts: {
            companyId: string;
            branchId: string | null;
            branchId2: string | null;
            propertyId: string | null;
            propertyId2: string | null;
        }) => nativeFinanceReadAll<{
            id: string;
            receivable: number;
            advance: number;
            deposit: number;
            refund_payable: number;
            unallocated: number;
            received: number;
            debit: number;
            credit: number;
        }>('finance_rd_pms_overview_ledger',[facts.companyId, facts.branchId, facts.branchId2, facts.propertyId, facts.propertyId2],db),
        exceptions: (facts: {
            companyId: string;
            branchId: string | null;
            branchId2: string | null;
            propertyId: string | null;
            propertyId2: string | null;
        }) => nativeFinanceReadAll<{
            id: string;
            property_id: string;
            guest_account_id: string;
            description: string;
            kind: string;
            total: number;
        }>('finance_rd_pms_overview_exceptions',[facts.companyId, facts.branchId, facts.branchId2, facts.propertyId, facts.propertyId2],db),
        documents: (facts: {
            companyId: string;
            branchId: string | null;
            branchId2: string | null;
            propertyId: string | null;
            propertyId2: string | null;
        }) => nativeFinanceReadAll<{
            id: string;
            property_id: string;
            guest_account_id: string;
            kind: string;
            finance_id: string | null;
            journal_id: string | null;
            finance_kind: string;
            created_at: number;
        }>('finance_rd_pms_overview_documents',[facts.companyId, facts.branchId, facts.branchId2, facts.propertyId, facts.propertyId2],db)
    };
}
