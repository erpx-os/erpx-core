import "server-only";
import {nativeFinanceReadScalarFirst} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
import { financePmsImport } from '@erpx/collaboration-server/public/native/native-finance-pms-import';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export function pmsImportFinanceFacts(db: SqlDatabase) {
    return {
        customer: (facts: {
            partyId: string | undefined;
            companyId: string;
        }) => nativeFinanceLockEffect('finance_lock_parties_rows', [facts.partyId,facts.companyId], db).first(),
        openingJournal: (facts: {
            journalId: string;
            companyId: string;
            chartId: string;
            businessDate: string;
        }) => nativeFinanceLockEffect('finance_lock_journals_rows', [facts.journalId,facts.companyId,facts.chartId,facts.businessDate], db).first(),
        openingInvoice: (facts: {
            openingInvoiceId: string;
            companyId: string;
            journalId: string;
            due: number;
            due2: number;
            receivable: string;
            partyId: string;
        }) => nativeFinanceLockEffect('finance_lock_invoices_rows', [facts.openingInvoiceId,facts.companyId,facts.journalId,facts.due,facts.due2,facts.receivable,facts.partyId], db).first(),
        receivableSchedules: (facts: {
            companyId: string;
            journalId: string;
        }) => nativeFinanceReadScalarFirst<number>('finance_rd_pms_import_receivable_count',[facts.companyId,facts.journalId],db,'count'),
        accountBalance: (facts: {
            journalId: string;
            account: string;
        }) => nativeFinanceReadScalarFirst<number>('finance_rd_pms_import_account_balance',[facts.journalId,facts.account],db,'value'),
        party: (facts: {
            partyId: string;
            companyId: string;
            fact2: string;
            name: string;
            now: number;
            now2: number;
        }) => financePmsImport(db, facts.companyId).party({ partyId: facts.partyId, companyId: facts.companyId, code: facts.fact2, name: facts.name, now: facts.now, now2: facts.now2 }).then(s => s.run()),
        payment: (facts: {
            paymentId: string;
            companyId: string;
            partyId: string;
            fact3: string;
            cutoverDate: string;
            total: number;
            opening_journal_id: string | null;
            created_by: string;
            approved_by: string;
            now: number;
            now2: number;
        }) => financePmsImport(db, facts.companyId).payment({ paymentId: facts.paymentId, companyId: facts.companyId, partyId: facts.partyId, paymentNumber: facts.fact3, cutoverDate: facts.cutoverDate, total: facts.total, journalId: facts.opening_journal_id, createdBy: facts.created_by, approvedBy: facts.approved_by, now: facts.now, now2: facts.now2 }).then(s => s.run())
    };
}
