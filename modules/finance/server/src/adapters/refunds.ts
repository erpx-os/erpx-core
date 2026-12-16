import {withRefundBankEvidenceConfirmation,withRefundBankEvidenceWorkspace,type RefundBankEvidenceReadScope} from '@erpx/finance-server/adapters/refund-bank-evidence';
import { nativeFinanceRefunds } from '@erpx/collaboration-server/public/native/native-finance-refunds';
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import {withFinancePurchasedRead} from "@erpx/finance-server/adapters/purchase-boundary";
import {financePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {financeSourceAccess} from "@erpx/finance-server/adapters/source-purchases";
import {withRefundPurchasedRead,withRefundPurchasedCommand,withServiceRefundCashPreparation,refundSourcePurchase,type ServiceRefundCashPreparationScope} from "@erpx/finance-server/adapters/refund-purchases";
import {financeCommandReceipts} from "@erpx/workflow-server/public/finance-command-receipts";
import { refundCashAccounts, refundCashAccountGuard, refundForeignCreditGuard } from '@erpx/commerce-server/public/finance-refund-source';
import { createRefunds } from '@erpx/finance-server/application/refunds';
import { refundApprovalSchema, refundInstructionSchema, refundExportSchema, refundConfirmationSchema, refundExceptionSchema, type Row } from '@erpx/finance-server/domain/refunds';
import { financeRefundProofFacts } from '@erpx/files-server/public/finance-refund-proof-sources';
import 'server-only';
import {nativeFinanceLockEffect} from './native-finance-lock';
import { nativeRefundNotification } from "./native-refund-notification";
import { z } from 'zod';
import { createHash } from 'node:crypto';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit,nativeFinanceCommandCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";
import { prepareAttachmentBinding } from "@erpx/files-server/public/attachments/service";
import {snapshotMoney} from '@erpx/finance-server/public/company-money';
export { refundApprovalSchema, refundInstructionSchema, refundExportSchema, refundConfirmationSchema, refundExceptionSchema } from '@erpx/finance-server/domain/refunds';
function scope(actor: WorkContext, alias = 'o') {
    return { sql: `${alias}.company_id=? AND (?::text IS NULL OR ${alias}.branch_id=?) AND (?::text IS NULL OR ${alias}.department_id=?)`, args: [actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId] };
}
export async function getRefund(actor: WorkContext, id: string) { return withRefundPurchasedRead(actor,{type:"obligation",id},db=>refundService(db).getRefund(actor,id)); }
export async function listRefunds(actor: WorkContext, forWork = false) { return withFinancePurchasedRead(actor,db=>refundService(db).listRefunds(actor,forWork),"finance.banking"); }
export async function refundWorkspace(actor: WorkContext, id: string) { return withRefundBankEvidenceWorkspace(actor,id,async(db,bankScope)=>{const sourcePurchase=await refundSourcePurchase(db,actor,id),data=await refundService(db,{historyOnly:sourcePurchase?!sourcePurchase.settleExisting:false,sourceOnly:!!sourcePurchase&&sourcePurchase.capability!=="finance.banking"},undefined,bankScope).refundWorkspace(actor,id),bankEvidenceImportable=Object.fromEntries(await Promise.all(data.instructions.map(async instruction=>[String(instruction.id),await bankScope.canImport(data.owner,instruction)] as const)));return {...data,sourcePurchase,...(data.instructions.length?{bankEvidenceImportable}:{}),...(Object.keys(bankScope.functionalCurrencies).length?{bankEvidenceFunctionalCurrencies:{...bankScope.functionalCurrencies}}:{})};}); }
export async function approveRefund(actor: WorkContext, id: string, input: z.input<typeof refundApprovalSchema>, key: string) { return withRefundPurchasedCommand(actor,{type:"obligation",id},{key,operation:"finance.refund.approve"},tx=>refundService(tx).approveRefund(actor,id,input,key)); }
export async function prepareRefundInstruction(actor: WorkContext, id: string, input: z.input<typeof refundInstructionSchema>, key: string) { return withServiceRefundCashPreparation(actor,id,key,(tx,cashScope)=>refundService(tx,undefined,cashScope).prepareRefundInstruction(actor,id,input,key)); }
/** Immutable export receipt; exporting never moves cash or marks an obligation paid. */
export async function exportRefundInstructions(actor: WorkContext, input: z.input<typeof refundExportSchema>, key: string) { const parsed=refundExportSchema.parse(input);return withRefundPurchasedCommand(actor,{type:"instructions",ids:parsed.instructions.map(row=>row.id)},{key,operation:"finance.refund.export"},tx=>refundService(tx).exportRefundInstructions(actor,parsed,key)); }
export async function recordRefundException(actor: WorkContext, id: string, input: z.input<typeof refundExceptionSchema>, key: string) { return withRefundPurchasedCommand(actor,{type:"instructions",ids:[id]},{key,operation:"finance.refund.exception"},tx=>refundService(tx).recordRefundException(actor,id,input,key)); }
export async function confirmRefundInstruction(actor: WorkContext, id: string, input: z.input<typeof refundConfirmationSchema>, key: string) { return withRefundBankEvidenceConfirmation(actor,id,refundConfirmationSchema.parse(input),key,tx=>refundService(tx).confirmRefundInstruction(actor,id,input,key),()=>withRefundPurchasedCommand(actor,{type:"instructions",ids:[id]},{key,operation:"finance.refund.confirm"},tx=>refundService(tx).confirmRefundInstruction(actor,id,input,key))); }
export async function refundWork(actor: WorkContext): Promise<WorkItem[]> {
 const database=(await holdingResources(actor.holdingId)).write,access=await financeSourceAccess(database,actor,["finance.banking","finance.sales-posting","finance.inventory-valuation"]);
 if(!Object.values(access).some(value=>value.history))return [];
 const items=await refundService(database).refundWork(actor);
 return Promise.all(items.map(async item=>{const source=await refundSourcePurchase(database,actor,item.id);return !source||source.settleExisting?item:{...item,canAct:false,actionKind:"work" as const,queue:item.queue==="completed"?"completed" as const:"waiting" as const,nextAction:"Review refund history",relationships:["team" as const]};}));
}
export async function recoverRefundExport(actor: WorkContext, id: string) { return withRefundPurchasedRead(actor,{type:"instructions",ids:[id]},db=>refundService(db).recoverRefundExport(actor,id),true); }
function refundService(provided?:SqlDatabase,presentation?:{historyOnly:boolean;sourceOnly:boolean},cashScope?:ServiceRefundCashPreparationScope,bankScope?:RefundBankEvidenceReadScope) {
    let pending: Promise<SqlDatabase> | undefined=provided?Promise.resolve(provided):undefined;
    const db = (actor: WorkContext) => pending ??= holdingResources(actor.holdingId).then(r => r.write);
    const journals = new Map<string, Awaited<ReturnType<typeof prepareJournal>>>();
    let stagedMoney: Awaited<ReturnType<typeof snapshotMoney>>['statement'] | undefined, proofBinding: Awaited<ReturnType<typeof prepareAttachmentBinding>> | null = null;
    return createRefunds({ error: (...args) => new ApiError(...args), permission: requirePermission, ready: async (actor) => { await db(actor); }, now: Date.now, hashBytes: value => createHash('sha256').update(value, 'utf8').digest('hex'), replay: async <Result>(actor:WorkContext,key:string,operation:string,id:string,input:unknown) => replayCommand<Result>(await db(actor), actor, key, operation, id, input), obligation: async (actor, id) => nativeFinanceReadFirst<Row>('finance_rd_refund_obligation_point_obligation', [id, actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId], await db(actor)), instruction: async (actor, id) => nativeFinanceReadFirst<Row>('finance_rd_refund_instruction_point',[id, actor.companyId],await db(actor)), chart: async (actor, id) => nativeFinanceReadFirst<{
            base_currency: string;
        }>('finance_rd_refund_active_chart_currency',[id, actor.companyId],await db(actor)), fxAccounts: async (actor, chartId, currency, gainId, lossId) => (await nativeFinanceReadAll<Row>('finance_rd_refund_fx_accounts',[actor.companyId, chartId, currency, gainId ?? '', lossId ?? ''],await db(actor))).results, prepareMoney: async (actor, input) => { stagedMoney = (await snapshotMoney(await db(actor), actor, input)).statement; }, prepareJournal: async (actor, input, key, status) => { const journal = await prepareJournal(await db(actor), actor, input, key, status); journals.set(journal.result.id, journal); return { result: { id: journal.result.id, fxRateMicros: journal.result.fxRateMicros } }; }, prepareProof: async (actor, input) => { proofBinding = await prepareAttachmentBinding(await db(actor), actor, input); }, list: async (facts) => { const { forWork, actor } = facts; const write = await db(actor); const s = scope(actor),filtered=forWork&&await financePackageEnforcementMode()==="enforced"; return (await nativeFinanceReadAll<Row>(filtered?'finance_rd_refund_obligation_work':forWork?'finance_rd_refund_obligation_all':'finance_rd_refund_obligation_page',[actor.userId, ...s.args],write)).results; }, workspaceInstructions: async (facts) => { const { id, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<Row>('finance_rd_refund_workspace_instructions',[id],write)).results; }, cashAccounts: async (facts) => { const { actor, owner } = facts; const write = await db(actor); return await refundCashAccounts(write, actor, owner); }, openPeriods: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<Row>('finance_rd_asset_policy_workspace_periods',[actor.companyId],write)).results; }, workspaceBank: async (facts) => { const { actor, owner } = facts; if(presentation?.historyOnly)return [];const write=await db(actor),cash=presentation?.sourceOnly?await refundCashAccounts(write,actor,owner):null;if(cash&&!cash.length)return [];const candidates=(await nativeFinanceReadAll<Row>(cash?'finance_rd_refund_bank_relevant':'finance_rd_refund_bank_plain',cash?[actor.companyId,owner.currency,cash.map(account=>account.id).join(','),owner.direction==="outgoing"?-1:1,owner.outstanding_minor]:[actor.companyId,owner.currency],write)).results;return bankScope?bankScope.candidates(owner,candidates):candidates; }, workspaceFx: async (facts) => { const { actor, owner } = facts; const write = await db(actor); return (await nativeFinanceReadAll<Row>('finance_rd_refund_workspace_fx_accounts',[actor.companyId, owner.chart_id],write)).results; }, commitApproveRefund: async (facts) => {
            const { actor, key, input, id, now } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, 'finance.refund.approve', input, id, input.expectedVersion + 1, { id, status: 'approved', version: input.expectedVersion + 1 }, 'collab_refund_approve', [input.beneficiaryName, input.beneficiaryAccount, input.reason, actor.userId, now, now, id], [
                nativeFinanceGuard('finance_guard_refund_obligation_pending',key,'obligation',[id,actor.companyId,input.expectedVersion]),
            ]);
        }, commitPrepareRefundInstruction: async (facts) => {
            const { actor, key, commandInput, instructionId, id, input, amount, row, now } = facts;
            const write = await db(actor);
            const serviceCash=await cashScope?.capture(id,input.cashAccountId);
            return nativeFinanceCommit(write, actor, key, 'finance.refund.prepare', commandInput, instructionId, 1, { id: instructionId, obligationId: id, status: 'prepared', version: 1 }, 'collab_refund_prepare', [instructionId, id, actor.companyId, amount, input.plannedDate, input.bankAccount, input.cashAccountId, input.fxGainAccountId ?? null, input.fxLossAccountId ?? null, actor.userId, now, now, now, id], [
                nativeFinanceGuard('finance_guard_refund_obligation_available',key,'available',[id,actor.companyId,input.expectedVersion,amount]),
                refundCashAccountGuard(write, actor, key, { cashAccountId: input.cashAccountId, chartId: row.chart_id, balanceAccountId: row.balance_account_id, billingCorrectionId: row.billing_correction_id ?? null,serviceCash:serviceCash??undefined }),
            ]);
        }, commitExportRefundInstructions: async (facts) => {
            const { actor, key, input, content, sha256, rows, now } = facts;
            const write = await db(actor);
            const exportSteps = rows.map(({ row }) => nativeFinanceGuard('finance_guard_refund_instruction_prepared',key,`instruction-${row.id}`,[row.id,actor.companyId,row.version]));
            return nativeFinanceCommit(write, actor, key, 'finance.refund.export', input, key, 1, { id: key, format: 'csv', content, sha256, rows: rows.length, confirmationRequired: true }, 'collab_refund_export', [sha256, rows.length, ...rows.map(({ row }) => row.id)], exportSteps);
        }, commitRecordRefundException: async (facts) => {
            const { actor, key, input, id, row, now, owner } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, 'finance.refund.exception', input, id, input.expectedVersion + 1, { id, status: input.outcome, version: input.expectedVersion + 1 }, 'collab_refund_exception', [input.outcome, input.evidence, actor.userId, now, id, now, owner.id], [
                nativeFinanceGuard('finance_guard_refund_instruction_status_version',key,'instruction',[id,actor.companyId,input.expectedVersion,row.status]),
            ]);
        }, bank: async (facts) => { const { input, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<Row>('finance_rd_fin4_bank_txn_row',[input.bankTransactionId, actor.companyId],write); }, proofSets: async (facts) => { const { actor, input } = facts; const write = await db(actor); return (await financeRefundProofFacts(write).readRefundProofSets(actor.companyId, input.attachmentSetIds)).results; }, commitConfirmRefundInstruction: async (facts) => {
            const { actor, key, input, id, paymentId, journal: journalPlan, fxJournal: fxJournalPlan, carrying, cashBase, gain, loss, owner, amount, foreignSource, sourceBase, outgoing, row, bank, now } = facts;
            const write = await db(actor);
            const journal = journals.get(journalPlan.result.id)!, fxJournal = fxJournalPlan ? journals.get(fxJournalPlan.result.id)! : null, snapshot = { statement: stagedMoney! }, attachmentBinding = proofBinding;
            return nativeFinanceCommandCommit(write, actor, key, 'finance.refund.confirm', input, id, input.expectedVersion + 1, { id, status: 'confirmed', version: input.expectedVersion + 1, paymentId, journalId: journal.result.id, fxJournalId: fxJournal?.result.id ?? null, baseCarryingMinor: carrying, cashBaseMinor: cashBase, realizedFxMinor: gain - loss, bankTransactionId: input.bankTransactionId }, [
                ...(attachmentBinding?.guards ?? []),
                nativeFinanceLockEffect('finance_lock_refund_obligations_rowu', [owner.id,actor.companyId], write),
                nativeFinanceGuard('finance_guard_refund_instruction_exported',key,'instruction',[id,actor.companyId,input.expectedVersion]),
                nativeFinanceGuard('finance_guard_refund_obligation_approved_floor',key,'obligation',[owner.id,actor.companyId,owner.version,amount]),
                ...(foreignSource ? [refundForeignCreditGuard(write, key, owner.id, sourceBase)] : []),
                nativeFinanceGuard('finance_guard_refund_bank_match', key, 'bank', [input.bankTransactionId, actor.companyId, input.bankVersion, outgoing ? -amount : amount, owner.currency, row.bank_account]),
                ...journal.steps,
                ...(fxJournal?.steps ?? []),
                await nativeFinanceRefunds(write, actor.companyId).paymentInsert([paymentId, actor.companyId, owner.party_id, outgoing ? 'refund' : 'receipt', `RF-${key}`, bank.transaction_date, owner.currency, amount, row.bank_account, journal.result.id, journal.result.fxRateMicros, cashBase, fxJournal?.result.id ?? null, actor.userId, owner.approved_by, actor.userId, now, now]),
                snapshot.statement,
                await nativeFinanceRefunds(write, actor.companyId).bankMatch([paymentId, input.bankTransactionId]),
                await nativeFinanceRefunds(write, actor.companyId).instructionConfirm([input.bankReference, input.evidence, paymentId, input.bankTransactionId, actor.userId, carrying, cashBase, fxJournal?.result.id ?? null, now, id]),
                await nativeFinanceRefunds(write, actor.companyId).obligationSettle([amount, sourceBase, carrying, amount, now, owner.id]),
                ...(attachmentBinding?.steps ?? []),
                await nativeRefundNotification(write, actor, key, String(owner.id), 'completed', 'Refund bank evidence matched: review the remaining obligation', actor.userId),
            ]);
        }, exportReceipt: async (facts) => { const { row, actor } = facts; const write = await db(actor); return financeCommandReceipts(write).refundExport(row.export_command_id); } });
}
