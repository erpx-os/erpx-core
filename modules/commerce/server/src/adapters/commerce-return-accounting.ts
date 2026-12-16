import 'server-only';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeCommerceGuard, nativeCommerceReadAll } from './native-commerce-read';
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { createCommerceReturnsApplication, type CommerceReturnsUnit } from "@erpx/commerce-server/application/commerce-return-accounting";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { attachmentsV2Readable } from "@erpx/files-server/public/attachments/feature";
import type { Posting } from "@erpx/commerce-server/application/commerce-return-accounting";
import { CommerceReturnsFinanceFacts } from "@erpx/finance-server/public/commerce-return-accounting-facts";
function unit(db: SqlDatabase): CommerceReturnsUnit<SqlStatement> {
    return {
        readFinanceJournalLines1: facts => CommerceReturnsFinanceFacts(db).readFinanceJournalLines1(facts),
        readFinanceJournalLines2: facts => CommerceReturnsFinanceFacts(db).readFinanceJournalLines2(facts),
        readFinanceJournalLines3: facts => CommerceReturnsFinanceFacts(db).readFinanceJournalLines3(facts),
        readCommerceReturns1: (facts: {
            id: string;
            returnId: string;
        }) => nativeCommerceReadAll<{
            account_id: string;
            transaction_amount: number;
            base_amount: number;
        }>('commerce_rd_return_credit_account_totals',[facts.id, facts.returnId],db).then(results=>({results})),
        prepareFinanceInvoices1: facts => CommerceReturnsFinanceFacts(db).prepareFinanceInvoices1(facts),
        prepareFinanceJournalLines1: facts => CommerceReturnsFinanceFacts(db).prepareFinanceJournalLines1(facts),
        guardRule1: (facts: {
            key: string;
            guardId: string;
            values: (string | number)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_return_credit_capacity', facts.values),
        guardRule2: facts => CommerceReturnsFinanceFacts(db).guardRule2(facts),
        prepareJournal: (arg0: WorkContext, arg1: {
            chartId: string;
            periodId: string;
            entryDate: string;
            currency: string;
            fxRate: string;
            memo: string;
            sourceType: string;
            sourceId: string;
            isOpening: false;
            lines: {
                accountId: string;
                debit: string;
                credit: string;
            }[];
        }, arg2: string, arg3: "draft") => prepareJournal(db, arg0, arg1, arg2, arg3)
    };
}
const application = createCommerceReturnsApplication<SqlStatement>({ clock: { now: () => Date.now() }, require: requirePermission, error: (status, code, message) => new ApiError(status, code, message), hash: sha256, forActor: async (actor) => unit((await holdingResources(actor.holdingId)).write), forContext: async () => { throw new Error("No registry context for this service"); }, attachmentReadable: attachmentsV2Readable, returnCompletionValues });
export function prepareReturnCredit(write: SqlDatabase, a: WorkContext, input: {
    key: string;
    invoiceId: string;
    returnId: string;
    periodId: string;
    entryDate: string;
    postings: Posting[];
}) { return application.prepareReturnCredit(unit(write), a, input); }
export function returnCompletionValues(input: {
    totalMinor: number;
    baseCreditMinor: number;
    outstandingMinor: number;
    baseOutstandingMinor: number;
}): {
    creditedMinor: number;
    refundMinor: number;
    baseCreditedMinor: number;
    baseRefundMinor: number;
    realizedFxMinor: number;
} { return application.returnCompletionValues(input); }
