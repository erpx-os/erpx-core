import {withFinancePurchasedCommand,withFinancePurchasedRead} from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceWithholding } from '@erpx/collaboration-server/public/native/native-finance-withholding';
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import { createWithholding } from '@erpx/finance-server/application/withholding';
import { withholdingCreditGuard } from '@erpx/commerce-server/public/finance-withholding-source';
import { createWithholdingSource } from '@erpx/finance-server/application/withholding-source';
import "server-only";
import { z } from "zod";
import { thaiFinanceTaxPack } from "@erpx/finance-ui/lib/thai-finance-tax-pack";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import {nativeFinanceLockEffect} from './native-finance-read';
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import {currentInvoiceLines} from '@erpx/finance-server/public/invoice-line-read';
import { requireCompanyTaxAuthority, reviewedTaxIdentity, taxIdentityGuards, taxSourceDigest } from "@erpx/finance-server/public/finance-tax-identities";
import { prepareThaiDocumentIssue } from "@erpx/finance-server/public/finance-thai-documents";
export { withholdingAssessmentSchema, withholdingDecisionSchema } from '@erpx/finance-server/domain/withholding';
import { withholdingAssessmentSchema, withholdingDecisionSchema, type Row, type Assessment, type Allocation, type WorkspaceInvoice, type CapturedWithholding } from '@erpx/finance-server/domain/withholding';
/** Generic gross-bank adapters cannot bypass a configured statutory owner. */
export async function assertControlledThaiTaxPaymentOwner(db: SqlDatabase, actor: WorkContext, paymentDate: string) { return withholdingService(actor, db).assertControlledThaiTaxPaymentOwner(actor, paymentDate); }
async function captureSemantic(db: SqlDatabase, actor: WorkContext, payment: Row, input: z.infer<typeof withholdingAssessmentSchema>): Promise<CapturedWithholding> { const captured = await createWithholdingSource({ error: (...args) => new ApiError(...args), digest: taxSourceDigest, reviewedIdentity: async (actor, id, partyId, date) => reviewedTaxIdentity(db, actor, id, partyId, date), bank: async (actor, id) => nativeFinanceReadFirst<Row>('finance_rd_withholding_bank_account', [id, actor.companyId], db), liability: async (actor, id) => nativeFinanceReadFirst<Row>('finance_rd_withholding_liability_account', [id, actor.companyId], db), invoice: async (actor, id) => nativeFinanceReadFirst<Row>('finance_rd_withholding_invoice', [id, actor.companyId], db), previousIncome: async (actor, id) => (await nativeFinanceReadAll<Row>('finance_rd_withholding_previous_income', [id, actor.companyId], db)).results, invoiceLines: async (companyId, id, revision) => currentInvoiceLines(db, actor, id, revision) }).captureSource(actor, payment, input); return captured; }
export async function prepareWithholdingAssessment(actor: WorkContext, paymentId: string, input: z.input<typeof withholdingAssessmentSchema>, commandId: string) { return withFinancePurchasedCommand(actor,{key:commandId,operation:"finance.withholding.prepare",purpose:"settle-existing",capability:"finance.tax"},tx=>withholdingService(actor, tx).prepareWithholdingAssessment(actor, paymentId, input, commandId)); }
export async function decideWithholdingAssessment(actor: WorkContext, id: string, input: z.input<typeof withholdingDecisionSchema>, commandId: string) { return withFinancePurchasedCommand(actor,{key:commandId,operation:`finance.withholding.${input.action}`,purpose:"settle-existing",capability:"finance.tax"},tx=>withholdingService(actor, tx).decideWithholdingAssessment(actor, id, input, commandId)); }
/** Optional only until a Company has installed a reviewed ordinary tax payer; never guesses a tax rate. */
export async function readyPaymentWithholding(db: SqlDatabase, actor: WorkContext, payment: Row, commandId: string, actualDate?: string, allocations?: Allocation[]) {
    const plan = await withholdingService(actor, db).readyPaymentWithholding(actor, payment, actualDate, allocations);
    if (!plan)
        return null;
    const { assessment, source, payer, payee, incomeMinor, taxMinor } = plan;
    return { assessment, source, payer, payee, incomeMinor, taxMinor, guards: [...capturedSourceGuards(db, actor, commandId, plan), ...taxIdentityGuards(db, actor, commandId, [payer, payee], 'withholding-identity'), nativeFinanceGuard('finance_guard_withholding_assessment_approved', commandId, 'approved-withholding', [assessment.id, actor.companyId, assessment.version, assessment.source_fingerprint])] };
}
export async function prepareWithholdingConsumption(db: SqlDatabase, actor: WorkContext, ready: NonNullable<Awaited<ReturnType<typeof readyPaymentWithholding>>>, input: {
    commandId: string;
    paymentId: string;
    bankTransactionId: string;
    bankDate: string;
    journalId: string;
}) {
    const { assessment } = ready, { documentInput, now } = withholdingService(actor, db).prepareWithholdingConsumption(ready, input), issue = documentInput ? await prepareThaiDocumentIssue(db, actor, documentInput) : null;
    return { documentId: issue?.id ?? null, steps: await Promise.all([nativeFinanceLockEffect('finance_lock_advisory_xact_hashed',[`finance-withholding-month:${actor.companyId}:${input.bankDate.slice(0, 7)}:${assessment.form_kind}`],db), writeConsumed(db, actor.companyId, assessment.id, now), ...(issue?.steps ?? [])]) };
}
function writeConsumed(db: SqlDatabase, companyId: string, id: string, now: number) { return nativeFinanceWithholding(db, companyId).consumed([now, now, id]); }
export async function prepareWithholdingReversal(db: SqlDatabase, actor: WorkContext, payment: Row, commandId: string, reversalJournalId: string, reason: string) {
    const plan = await withholdingService(actor, db).prepareWithholdingReversal(actor, payment);
    if (!plan)
        return [];
    const { assessment, docs, now } = plan;
    return await Promise.all([nativeFinanceLockEffect('finance_lock_advisory_xact_hashed',[`finance-withholding-month:${actor.companyId}:${String(payment.journal_entry_date ?? payment.payment_date).slice(0, 7)}:${assessment.form_kind}`],db), nativeFinanceGuard('finance_guard_withholding_unremitted', commandId, "withholding-not-remitted", [assessment.id]), nativeFinanceGuard('finance_guard_withholding_assessment_consumed', commandId, "withholding-reversal", [assessment.id, actor.companyId, assessment.version]), nativeFinanceWithholding(db, actor.companyId).reversed([reversalJournalId, now, assessment.id]), ...docs.map((doc, index) => nativeFinanceWithholding(db, actor.companyId).thaiDocumentCancel([`thai-cancel-${commandId}-${index}`, doc.id, actor.companyId, reason, actor.userId, commandId, now]))]);
}
export async function withholdingWorkspace(actor: WorkContext, paymentId?: string) { return withFinancePurchasedRead(actor,db=>withholdingService(actor, db).withholdingWorkspace(actor, paymentId),"finance.tax"); }
function capturedSourceGuards(db: SqlDatabase, actor: WorkContext, commandId: string, captured: CapturedWithholding) { const { bank, liability, invoiceGuards } = captured; return [nativeFinanceGuard('finance_guard_withholding_bank_account', commandId, 'withholding-bank-account', [bank.id, actor.companyId, bank.version]), nativeFinanceGuard('finance_guard_withholding_liability_account_active', commandId, 'withholding-liability-account', [liability.id, actor.companyId, liability.version]), ...invoiceGuards.flatMap(invoice => [nativeFinanceGuard('finance_guard_withholding_invoice_posted', commandId, `invoice-${invoice.invoiceId}`, [invoice.invoiceId, actor.companyId, invoice.version, invoice.outstandingMinor]), nativeFinanceGuard('finance_guard_supplier_reservation', commandId, `supplier-${invoice.invoiceId}`, [invoice.invoiceId]), withholdingCreditGuard(db, actor, commandId, invoice.invoiceId)])]; }
function withholdingService(actor: WorkContext, provided?: SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined = provided ? Promise.resolve(provided) : undefined;
    const db = (actor: WorkContext) => pending ??= holdingResources(actor.holdingId).then(r => r.write);
    return createWithholding({ error: (...args) => new ApiError(...args), authorizeTax: requireCompanyTaxAuthority, ready: async (actor) => { await db(actor); }, now: Date.now, digest: taxSourceDigest, replay: async (actor, key, operation, id, input) => replayCommand(await db(actor), actor, key, operation, id, input), capture: async (actor, payment, input) => captureSemantic(await db(actor), actor, payment, input), payment: async (actor, id) => nativeFinanceReadFirst<Row>('finance_rd_fin4_payment_row',[id, actor.companyId],await db(actor)), assessment: async (actor, id) => nativeFinanceReadFirst<Assessment>('finance_rd_withholding_assessment_row', [id, actor.companyId], await db(actor)), configuredOwner: async (actor, date) => !!await nativeFinanceReadFirst('finance_rd_withholding_configured_owner', [actor.companyId, date, date], await db(actor)), configuredSupplier: async (actor, payment, date) => !!await nativeFinanceReadFirst('finance_rd_withholding_configured_supplier', [actor.companyId, date, date, payment.party_id, actor.companyId], await db(actor)), approvedAssessment: async (actor, payment) => nativeFinanceReadFirst<Assessment>('finance_rd_withholding_approved_assessment', [payment.withholding_assessment_id, actor.companyId, payment.id], await db(actor)), reviewedIdentity: async (actor, id, partyId, date) => reviewedTaxIdentity(await db(actor), actor, id, partyId, date), consumedAssessment: async (actor, payment) => nativeFinanceReadFirst<Row>('finance_rd_withholding_consumed_assessment', [payment.withholding_assessment_id, actor.companyId], await db(actor)), remitted: async (id) => !!await nativeFinanceReadFirst('finance_rd_withholding_remitted',[id],await pending!), paymentDocuments: async (actor, payment) => (await nativeFinanceReadAll<{ id: string }>('finance_rd_withholding_payment_documents', [payment.id, actor.companyId], await db(actor))).results, workspaceIdentities: async (actor) => (await nativeFinanceReadAll<Row>('finance_rd_withholding_workspace_identities', [actor.companyId], await db(actor))).results, workspaceAssessments: async (actor, paymentId) => (await nativeFinanceReadAll<Row>(paymentId ? 'finance_rd_withholding_workspace_assessments_payment' : 'finance_rd_withholding_workspace_assessments', paymentId ? [actor.companyId, paymentId] : [actor.companyId], await db(actor))).results, workspaceDocuments: async (actor, paymentId) => (await nativeFinanceReadAll<Row>(paymentId ? 'finance_rd_withholding_workspace_documents_payment' : 'finance_rd_withholding_workspace_documents', paymentId ? [actor.companyId, paymentId] : [actor.companyId], await db(actor))).results, workspaceAccounts: async (actor) => (await nativeFinanceReadAll<Row>('finance_rd_withholding_workspace_accounts',[actor.companyId],await db(actor))).results, workspaceInvoices: async (actor, payment) => (await nativeFinanceReadAll<WorkspaceInvoice>('finance_rd_withholding_workspace_invoices', [actor.companyId, payment.party_id], await db(actor))).results, invoiceLines: async (companyId, id, revision) => currentInvoiceLines(await pending!, actor, id, revision), commitPreparation: async ({ actor, paymentId, input, commandId, id, operation, payment, captured, formKind, now }) => {
            const write = await db(actor);
            const lines = captured.source.lines.map((line, ordinal) => [`${id}:line:${ordinal}`, id, actor.companyId, line.invoiceId, line.invoiceVersion, line.lineRevision, line.sourceLineId, line.description, line.category, line.contractRef, line.contractTotalMinor, line.allocatedGrossMinor, line.priorPaidGrossMinor, line.originalIncomeMinor, line.incomeMinor, line.priorWithheldMinor, line.rateBps, line.taxMinor, JSON.stringify(line.source), ordinal, now]);
            return nativeFinanceCommit(write, actor, commandId, operation, input, id, 1, { id, status: "draft", version: 1, incomeMinor: captured.incomeMinor, taxMinor: captured.taxMinor, netBankMinor: Number(payment.amount_minor) - captured.taxMinor }, 'collab_wh_assessment_insert', [
                id, actor.companyId, paymentId, input.expectedVersion, captured.payer.id, captured.payer.version, captured.payee.id, captured.payee.version, captured.source.liabilityAccountId, captured.source.liabilityAccountVersion, payment.payment_date, formKind, payment.amount_minor, captured.incomeMinor, captured.taxMinor, taxSourceDigest(captured.source), JSON.stringify(captured.source), thaiFinanceTaxPack.version, taxSourceDigest(thaiFinanceTaxPack), input.classificationEvidence, actor.userId, now, now,
                lines.length, ...lines.flat(),
            ], [
                nativeFinanceGuard('finance_guard_withholding_payment_draft_creator', commandId, "payment", [paymentId, actor.companyId, input.expectedVersion, actor.userId]),
                nativeFinanceGuard('finance_guard_withholding_assessment_absent', commandId, "one-assessment", [paymentId]),
                ...taxIdentityGuards(write, actor, commandId, [captured.payer, captured.payee]), ...capturedSourceGuards(write, actor, commandId, captured),
            ]);
        }, commitDecision: async ({ actor, id, input, commandId, operation, assessment, current, approvalPayment, status, now }) => {
            const write = await db(actor), guards: SqlStatement[] = [nativeFinanceGuard('finance_guard_withholding_assessment_draft', commandId, 'assessment', [id, actor.companyId, input.expectedVersion])];
            const decision = [status, actor.userId, input.reason, now, now, id];
            if (current && approvalPayment) {
                guards.push(...capturedSourceGuards(write, actor, commandId, current), ...taxIdentityGuards(write, actor, commandId, [current.payer, current.payee]), nativeFinanceGuard('finance_guard_withholding_payment_draft', commandId, "payment", [approvalPayment.id, actor.companyId, approvalPayment.version]));
            }
            const approve = Boolean(current && approvalPayment);
            return nativeFinanceCommit(write, actor, commandId, operation, input, id, input.expectedVersion + 1, { id, status, version: input.expectedVersion + 1 }, approve ? 'collab_wh_assessment_approve' : 'collab_wh_assessment_decision', approve ? [id, assessment.tax_minor, now, approvalPayment!.id, ...decision] : decision, guards);
        } });
}
