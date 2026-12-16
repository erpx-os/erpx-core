import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceOwnerWriteSystem } from './native-finance-owner-write';
import { nativeFinanceGuard, nativeFinanceReadAll, nativeFinanceReadFirst} from './native-finance-read';
import { registeredGroupPurchases, requireGroupCompanyHistory, groupHistoryPredicate } from "@erpx/finance-server/adapters/group-purchase-sources";
import { financeTransaction } from '@erpx/finance-server/public/finance-transactions';
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import {decimalToMinor,minorToDecimal} from '@erpx/finance-server/public/money-primitives';
import { holdingResources as nativeHoldingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { replayCommand as nativeReplayCommand } from '@erpx/workflow-server/public/commands';
import {nativeFinanceCommandCommit} from '@erpx/finance-ui/public/native/native-finance-owner-envelope';
import { ApiError as NativeApiError } from '@erpx/platform-runtime-server/public/http';
import { type ConsolidationRun, type ConsolidationElimination, type ConsolidationAccount, consolidationRunSchema, consolidationDecisionSchema, consolidationEliminationSchema, consolidationEliminationDecisionSchema, type EliminationAction, transition } from '@erpx/finance-server/domain/finance-consolidation';
import { createFinanceConsolidationApplication, type FinanceConsolidationRepository, type FinanceConsolidationPorts } from '@erpx/finance-server/application/finance-consolidation';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
export { consolidationRunSchema } from '@erpx/finance-server/domain/finance-consolidation';
export { consolidationDecisionSchema } from '@erpx/finance-server/domain/finance-consolidation';
export { consolidationEliminationSchema } from '@erpx/finance-server/domain/finance-consolidation';
export { consolidationEliminationDecisionSchema } from '@erpx/finance-server/domain/finance-consolidation';
function nativePorts(provided?: SqlDatabase, owned = false, inheritedHistory?: (company:string)=>string): FinanceConsolidationPorts<SqlStatement> {
    let database = provided!;
    let historySql: (company:string)=>string = inheritedHistory ?? (()=>"TRUE");
    const repository: FinanceConsolidationRepository<SqlStatement> = { readConsolidationRunWorkspaceRunseliminationsaccounts(holdingId: string) {
            const kind = historySql("source->>'company_id'") === "TRUE" ? 'finance_rd_consolidation_run_list' : 'finance_rd_consolidation_run_list_enforced';
            return nativeFinanceReadAll<ConsolidationRun>(kind, [holdingId], database);
        },
        readConsolidationRunWorkspaceRunseliminationsaccounts2(holdingId: string) {
            const kind = historySql("source->>'company_id'") === "TRUE" ? 'finance_rd_consolidation_elim_holding' : 'finance_rd_consolidation_elim_holding_enforced';
            return nativeFinanceReadAll<ConsolidationElimination>(kind, [holdingId], database);
        },
        readConsolidationRunWorkspaceRunseliminationsaccounts3(holdingId: string) {
            const kind = historySql("a.company_id") === "TRUE" ? 'finance_rd_consolidation_accounts_chart' : 'finance_rd_consolidation_accounts_chart_enforced';
            return nativeFinanceReadAll<ConsolidationAccount>(kind, [holdingId], database);
        },
        readEntityPeriodsEntities(holdingId: string) {
            return nativeFinanceReadAll<{
                company_id: string;
                reporting_name: string;
                functional_currency: string;
            }>('finance_rd_consolidation_entities', [holdingId], database);
        },
        async readEntityPeriodsPeriod(company_id: string, asOfDate: string) {
            await requireGroupCompanyHistory(database,company_id);
            return nativeFinanceReadFirst<{
                id: string;
                name: string;
                end_date: string;
                close_version: number;
            }>('finance_rd_consolidation_period', [company_id, asOfDate], database);
        },
        async readSnapshotAccounts(companyId: string, periodId: string) {
            await requireGroupCompanyHistory(database,companyId);
            return nativeFinanceReadAll<Record<string, string | number | null>>('finance_rd_consolidation_snapshot_accounts', [companyId, periodId], database);
        },
        readSnapshotIntercompany(holdingId: string) {
            const kind = historySql("intercompany") === "TRUE" ? 'finance_rd_consolidation_intercompany_list' : 'finance_rd_consolidation_intercompany_list_enforced';
            return nativeFinanceReadAll<Record<string, string | number | null>>(kind, [holdingId], database);
        },
        readConsolidationAccountsRows(holdingId: string, unique: string[]) {
            const kind = historySql("a.company_id") === "TRUE" ? 'finance_rd_consolidation_accounts_ids' : 'finance_rd_consolidation_accounts_ids_enforced';
            return nativeFinanceReadAll<ConsolidationAccount>(kind, [holdingId, unique.join(',')], database);
        },
        readConsolidationRunRun(runId: string, holdingId: string) {
            const kind = historySql("source->>'company_id'") === "TRUE" ? 'finance_rd_consolidation_run_by_id' : 'finance_rd_consolidation_run_by_id_enforced';
            return nativeFinanceReadFirst<ConsolidationRun>(kind, [runId, holdingId], database);
        },
        readCreateConsolidationEliminationTransaction(sourceTransactionId: string, holdingId: string) {
            const kind = historySql("intercompany") === "TRUE" ? 'finance_rd_consolidation_intercompany_row' : 'finance_rd_consolidation_intercompany_row_enforced';
            return nativeFinanceReadFirst<{ id: string; status: string; currency: string; amount_minor: number; source_company_id: string; target_company_id: string }>(kind, [sourceTransactionId, holdingId], database);
        },
        guard11(key: string, value: "elimination-unique-source", runId: string, sourceTransactionId: string) { return nativeFinanceGuard('finance_guard_consolidation_elimination_source_unique', key, value, [runId, sourceTransactionId]); },
        async stageCreateConsolidationEliminationEffect(id: string, runId: string, description: string, debitAccountId: string, creditAccountId: string, amount: number, sourceTransactionId: string, userId: string, now: number, now2: number, value: string) {
            return await nativeFinanceOwnerWriteSystem(database, 'system', 'elimination_insert', [id, runId, description, debitAccountId, creditAccountId, amount, sourceTransactionId, userId, now, now2, value]);
        },
        async stageCreateConsolidationEliminationEffect2(value: string, id: string, runId: string, holdingId: string, value2: "proposed", value3: null, value4: "proposed", userId: string, value5: 1, value6: "Elimination account pair prepared from a settled intercompany source.", value7: string, now: number) { return await nativeFinanceOwnerWriteSystem(database, holdingId, 'elimination_event_prepare', [value, id, runId, holdingId, value2, value3, value4, userId, value5, value6, value7, now]); },
        readDecideConsolidationEliminationRow(eliminationId: string, holdingId: string) {
            return nativeFinanceReadFirst<ConsolidationElimination & {
                run_status: string;
                as_of_date: string;
                presentation_currency: string;
                source_hash: string;
                source_snapshot_json: string;
            }>('finance_rd_consolidation_elimination_row', [eliminationId, holdingId], database);
        },
        guard15(key: string, value: "elimination-version", eliminationId: string, expectedVersion: number, from: "proposed" | "approved") { return nativeFinanceGuard('finance_guard_consolidation_elimination_version', key, value, [eliminationId, expectedVersion, from]); },
        async stageDecideConsolidationEliminationEffect(userId: string, now: number, now2: number, eliminationId: string, expectedVersion: number) { return await nativeFinanceOwnerWriteSystem(database, 'system', 'elimination_approve', [userId, now, now2, eliminationId, expectedVersion]); },
        readDecideConsolidationEliminationLineCount(journalId: string) {
            return nativeFinanceReadFirst<{
                count: number;
            }>('finance_rd_consolidation_journal_line_count', [journalId], database);
        },
        guard18(key: string, value: "elimination-journal-not-reversed", journalId: string) { return nativeFinanceGuard('finance_guard_consolidation_journal_not_reversed', key, value, [journalId]); },
        guard19(key: string, value: "elimination-lines-unique", value2: string) { return nativeFinanceGuard('finance_guard_consolidation_journal_line_unique', key, value, [value2]); },
        async stageDecideConsolidationEliminationEffect2(journalId: string, run_id: string, holdingId: string, journalNumber: string, as_of_date: string, presentation_currency: string, value: "Controlled Group Finance elimination journal", source_hash: string, created_by: string | number | null, userId: string, now: number, now2: number, now3: number) {
            return await nativeFinanceOwnerWriteSystem(database, holdingId, 'journal_insert', [journalId, run_id, holdingId, journalNumber, as_of_date, presentation_currency, value, source_hash, created_by, userId, now, now2, now3]);
        },
        async stageDecideConsolidationEliminationEffect3(value: string, journalId: string, debit_account_id: string, description: string, amount_minor: number, ordinal: number) { return await nativeFinanceOwnerWriteSystem(database, 'system', 'journal_lines_debit', [value, journalId, debit_account_id, description, amount_minor, ordinal]); },
        async stageDecideConsolidationEliminationEffect4(value: string, journalId: string, credit_account_id: string, description: string, amount_minor: number, value2: number) { return await nativeFinanceOwnerWriteSystem(database, 'system', 'journal_lines_credit', [value, journalId, credit_account_id, description, amount_minor, value2]); },
        async stageDecideConsolidationEliminationEffect5(userId: string, now: number, now2: number, journalId: string, run_id: string) { return await nativeFinanceOwnerWriteSystem(database, 'system', 'journal_post', [userId, now, now2, journalId, run_id]); },
        async stageDecideConsolidationEliminationEffect6(journalId: string, userId: string, now: number, now2: number, eliminationId: string, expectedVersion: number) { return await nativeFinanceOwnerWriteSystem(database, 'system', 'elimination_post', [journalId, userId, now, now2, eliminationId, expectedVersion]); },
        async stageDecideConsolidationEliminationEffect7(value: string, eliminationId: string, run_id: string, holdingId: string, event: "approved" | "posted", status: "proposed" | "approved", to: "approved" | "posted", userId: string, version: number, reason: string, value2: string, now: number) { return await nativeFinanceOwnerWriteSystem(database, holdingId, 'elimination_event_decide', [value, eliminationId, run_id, holdingId, event, status, to, userId, version, reason, value2, now]); },
        readCreateConsolidationRunDuplicate(holdingId: string, asOfDate: string, presentationCurrency: string) {
            return nativeFinanceReadFirst<{
                id: string;
            }>('finance_rd_consolidation_run_duplicate', [holdingId, asOfDate, presentationCurrency], database);
        },
        guard27(key: string, value: "consolidation-unique", holdingId: string, asOfDate: string, presentationCurrency: string) { return nativeFinanceGuard('finance_guard_consolidation_run_unique', key, value, [holdingId, asOfDate, presentationCurrency]); },
        async stageCreateConsolidationRunEffect(id: string, holdingId: string, presentationCurrency: string, asOfDate: string, value: string, sourceHash: string, userId: string, now: number, now2: number) { return await nativeFinanceOwnerWriteSystem(database, holdingId, 'run_insert', [id, holdingId, presentationCurrency, asOfDate, value, sourceHash, userId, now, now2]); },
        async stageCreateConsolidationRunEffect2(value: string, id: string, holdingId: string, value2: "prepared", value3: null, value4: "draft", userId: string, value5: 1, value6: "Consolidation snapshot prepared from closed company periods.", value7: string, now: number) { return await nativeFinanceOwnerWriteSystem(database, holdingId, 'run_event_prepare', [value, id, holdingId, value2, value3, value4, userId, value5, value6, value7, now]); },
        readDecideConsolidationRunRun(runId: string, holdingId: string) {
            const kind = historySql("source->>'company_id'") === "TRUE" ? 'finance_rd_consolidation_run_by_id' : 'finance_rd_consolidation_run_by_id_enforced';
            return nativeFinanceReadFirst<ConsolidationRun>(kind, [runId, holdingId], database);
        },
        readDecideConsolidationRunPending(runId: string) { return nativeFinanceReadFirst('finance_rd_consolidation_proposed_pending',[runId],database); },
        readDecideConsolidationRunPending2(runId: string) { return nativeFinanceReadFirst('finance_rd_consolidation_unposted_pending',[runId],database); },
        async stageDecideConsolidationRunUpdate(action: keyof typeof transition, userId: string, now: number, runId: string, holdingId: string, expectedVersion: number) {
            const rule = transition[action];
            const kind = action === "review" ? "consolidation_run_update_review" : action === "approve" ? "consolidation_run_update_approve" : "consolidation_run_update_publish";
            const values = action === "review" ? [rule.to, userId, now, now] : action === "approve" ? [rule.to, userId, now] : [rule.to, userId, now, now];
            return await nativeFinanceOwnerWriteSystem(database, holdingId, kind, [...values, runId, holdingId, rule.from, expectedVersion]);
        },
        async stageDecideConsolidationRunEvent(value: string, runId: string, holdingId: string, event: "approved" | "reviewed" | "published", status: "approved" | "draft" | "review", to: "approved" | "review" | "published", userId: string, version: number, reason: string, value2: string, now: number) { return await nativeFinanceOwnerWriteSystem(database, holdingId, 'run_event_decide', [value, runId, holdingId, event, status, to, userId, version, reason, value2, now]); },
        guard35(key: string, value: "consolidation-version", runId: string, holdingId: string, from: "approved" | "draft" | "review", expectedVersion: number) { return nativeFinanceGuard('finance_guard_consolidation_run_version', key, value, [runId, holdingId, from, expectedVersion]); },
        readConsolidationDetailRow(id: string, holdingId: string) {
            const kind = historySql("source->>'company_id'") === "TRUE" ? 'finance_rd_consolidation_run_by_id' : 'finance_rd_consolidation_run_by_id_enforced';
            return nativeFinanceReadFirst<ConsolidationRun>(kind, [id, holdingId], database);
        },
        readConsolidationDetailEffect(id: string) {
            const kind = historySql("source->>'company_id'") === "TRUE" ? 'finance_rd_consolidation_elim_run' : 'finance_rd_consolidation_elim_run_enforced';
            return nativeFinanceReadAll<ConsolidationElimination>(kind, [id], database);
        },
        readConsolidationEliminationDetailElimination(id: string, holdingId: string) { return nativeFinanceReadFirst<ConsolidationElimination>('finance_rd_consolidation_elimination_detail', [id, holdingId], database); } };
    return { repository, clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, commands: { replay: (...args) => nativeReplayCommand(database, ...args), commit: (...args) => nativeFinanceCommandCommit(database, ...args) }, prepare: async (holding) => {
            historySql=await groupHistoryPredicate();
            if (!provided)
                database = (await nativeHoldingResources(holding)).write;
        }, batch: effects => database.batch(effects), transaction: run => owned && provided ? run(nativePorts(provided,true,historySql)) : financeTransaction(database, tx => run(nativePorts(tx,true,historySql))), digestBytes: bytes => crypto.subtle.digest('SHA-256', bytes), requirePermission: (...args) => fromNativeSync(() => requirePermission(...args)), decimalToMinor: (...args) => fromNativeSync(() => decimalToMinor(...args)), minorToDecimal: (...args) => fromNativeSync(() => minorToDecimal(...args)) };
}
function application(provided?: SqlDatabase, owned = false) { return createFinanceConsolidationApplication(nativePorts(provided,owned)); }
function fromNativeSync<Result>(run: () => Result): Result {
    try {
        return run();
    }
    catch (error) {
        if (error instanceof NativeApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function invoke<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new NativeApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function consolidationRunWorkspace(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).consolidationRunWorkspace(actor)),"finance.advanced"); }
export async function createConsolidationElimination(actor: WorkContext, runId: string, input: z.infer<typeof consolidationEliminationSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.consolidation.elimination.propose",purpose:"settle-existing",capability:"finance.advanced",companyPurchases:db=>registeredGroupPurchases(db,actor)},tx=>invoke(()=>application(tx,true).createConsolidationElimination(actor,runId,input,key))); }
export async function decideConsolidationElimination(actor: WorkContext, eliminationId: string, action: EliminationAction, input: z.infer<typeof consolidationEliminationDecisionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.consolidation.elimination.${action}`,purpose:"settle-existing",capability:"finance.advanced",companyPurchases:db=>registeredGroupPurchases(db,actor)},tx=>invoke(()=>application(tx,true).decideConsolidationElimination(actor,eliminationId,action,input,key))); }
export async function createConsolidationRun(actor: WorkContext, input: z.infer<typeof consolidationRunSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.consolidation.prepare",purpose:"settle-existing",capability:"finance.advanced",companyPurchases:db=>registeredGroupPurchases(db,actor)},tx=>invoke(()=>application(tx,true).createConsolidationRun(actor,input,key))); }
export async function decideConsolidationRun(actor: WorkContext, runId: string, action: keyof typeof transition, input: z.infer<typeof consolidationDecisionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.consolidation.${action}`,purpose:"settle-existing",capability:"finance.advanced",companyPurchases:db=>registeredGroupPurchases(db,actor)},tx=>invoke(()=>application(tx,true).decideConsolidationRun(actor,runId,action,input,key))); }
export async function consolidationDetail(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).consolidationDetail(actor, id)),"finance.advanced"); }
export async function consolidationEliminationDetail(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).consolidationEliminationDetail(actor, id)),"finance.advanced"); }
