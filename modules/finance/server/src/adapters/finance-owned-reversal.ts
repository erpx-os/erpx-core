import {nativeFinanceReadFirst,nativeFinanceGuard} from './native-finance-read';
import { createOwnedJournalReversal } from '@erpx/finance-server/application/owned-reversal';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { financeOwnedReversal } from '@erpx/collaboration-server/public/native/native-finance-owned-reversal';
/** Owner supplies the journal reference; never exposed as a public journal command. */
export async function prepareOwnedJournalReversal(db: SqlDatabase, actor: WorkContext, journalId: string, sourceType: "book_adjustment" | "business_recognition" | "instrument_payment" | "asset_policy_depreciation", sourceId: string, input: {
    periodId: string;
    entryDate: string;
    reason: string;
}, key: string) {
    const { id, now, source, journalSourceType } = await createOwnedJournalReversal({ error: (...args) => new ApiError(...args), now: Date.now, source: (actor, journalId, sourceType, sourceId) => nativeFinanceReadFirst<{
            version: number;
            entry_date: string;
        }>('finance_rd_owned_reversal_source_journal', [journalId, actor.companyId, sourceType, sourceId], db) })(actor, journalId, sourceType, sourceId, input, key);
    return {
        id,
        steps: [
            nativeFinanceGuard('finance_guard_owned_reversal_source_journal', key, "source-journal", [journalId, actor.companyId, source.version]),
            nativeFinanceGuard('finance_guard_period_open_dates', key, "reversal-period", [input.periodId, actor.companyId, input.entryDate, input.entryDate]),          await financeOwnedReversal(db, actor.companyId).reversalJournal({ id, companyId: actor.companyId, periodId: input.periodId, journalNumber: `REV-${key}`, entryDate: input.entryDate, sourceType: journalSourceType, reason: input.reason, userId: actor.userId, now, sourceJournalId: journalId }),          await financeOwnedReversal(db, actor.companyId).reversalLines({ id, journalId: id, sourceJournalId: journalId }),          await financeOwnedReversal(db, actor.companyId).reverseSource({ userId: actor.userId, now, sourceJournalId: journalId }),
        ],
    };
}
