import {withFinancePurchasedCommand,withFinancePurchasedRead} from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceThaiDocuments } from '@erpx/collaboration-server/public/native/native-finance-thai-documents';
import { nativeFinanceGuard, nativeFinanceReadAll, nativeFinanceReadFirst, nativeFinanceReadScalarFirst, nativeFinanceLockEffect } from './native-finance-read';
import { salesInvoiceLines } from "@erpx/finance-server/adapters/sales-lines";
import type { IssueSummary } from '@erpx/finance-server/domain/thai-documents';
import { createThaiDocuments } from '@erpx/finance-server/application/thai-documents';
import type { FinanceRow } from '@erpx/finance-server/domain/finance';
import "server-only";
import { createHash } from "node:crypto";
import { z } from "zod";
import { type ThaiDocumentSnapshot } from "@erpx/finance-ui/lib/finance-thai-document";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommandCommit,nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { currentTaxSignerGuards, requireCompanyTaxAuthority, reviewedTaxIdentity, taxIdentityGuards, taxSourceDigest, type TaxIdentity } from "@erpx/finance-server/public/finance-tax-identities";
export { thaiDocumentChangeSchema, thaiDocumentDecisionSchema, thaiInvoiceIssueSchema } from '@erpx/finance-server/domain/thai-documents';
import { thaiDocumentChangeSchema, thaiDocumentDecisionSchema, thaiInvoiceIssueSchema, type IssuedDocument } from '@erpx/finance-server/domain/thai-documents';
export async function prepareThaiDocumentIssue(db: SqlDatabase, actor: WorkContext, input: {
    snapshot: Omit<ThaiDocumentSnapshot, "documentNumber">;
    payer: TaxIdentity;
    payee: TaxIdentity;
    paymentId?: string;
    invoiceId?: string;
    assessmentId?: string;
    previous?: IssuedDocument;
    commandId: string;
}): Promise<IssueSummary & {
    steps: SqlStatement[];
}> {
    const { snapshot, payer, payee, commandId } = input;
    const { id, documentNumber: number, sha256, html, complete, fingerprint, year, last, now } = await documentService(db).prepareThaiDocumentIssue(actor, input);
    return { id, documentNumber: number, sha256, html, steps: [
            ...(snapshot.kind === "withholding_certificate" ? [nativeFinanceLockEffect('finance_lock_advisory_xact_hashed',[`finance-withholding-month:${actor.companyId}:${String(snapshot.paymentDate).slice(0, 7)}:${snapshot.formKind}`],db)] : []),
            ...(snapshot.kind === "withholding_certificate" ? await currentTaxSignerGuards(db, actor, payer, commandId) : []),
            ...taxIdentityGuards(db, actor, commandId, [payer, payee]),
            await nativeFinanceThaiDocuments(db, actor.companyId).sequenceSeed([actor.companyId, snapshot.kind, year]),
            nativeFinanceGuard('finance_guard_thai_document_number', commandId, "thai-document-number", [actor.companyId, snapshot.kind, year, last]),
            await nativeFinanceThaiDocuments(db, actor.companyId).sequenceBump([actor.companyId, snapshot.kind, year, last]),
            await nativeFinanceThaiDocuments(db, actor.companyId).issue([id, actor.companyId, snapshot.kind, number, snapshot.issueDate, input.paymentId ?? null, input.invoiceId ?? null, input.assessmentId ?? null, input.previous?.id ?? null, snapshot.edition, payer.id, payee.id, fingerprint, JSON.stringify(complete), html, sha256, snapshot.reason, actor.userId, commandId, now]),
            await nativeFinanceThaiDocuments(db, actor.companyId).eventIssued([`thai-event-${commandId}`, id, actor.companyId, snapshot.reason, actor.userId, commandId, now]),
        ] };
}
export async function issueThaiTaxInvoice(actor: WorkContext, invoiceId: string, input: z.input<typeof thaiInvoiceIssueSchema>, commandId: string) { return withFinancePurchasedCommand(actor,{key:commandId,operation:"finance.thai-tax-invoice.issue",purpose:"settle-existing",capability:"finance.tax"},tx=>documentService(tx).issueThaiTaxInvoice(actor, invoiceId, input, commandId)); }
export async function thaiDocumentDetail(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>documentService(db).thaiDocumentDetail(actor, id),"finance.tax"); }
export async function thaiDocumentExport(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>documentService(db).thaiDocumentExport(actor, id),"finance.tax"); }
export async function prepareThaiDocumentChange(actor: WorkContext, documentId: string, input: z.input<typeof thaiDocumentChangeSchema>, commandId: string) { return withFinancePurchasedCommand(actor,{key:commandId,operation:"finance.thai-document.change.prepare",purpose:"settle-existing",capability:"finance.tax"},tx=>documentService(tx).prepareThaiDocumentChange(actor, documentId, input, commandId)); }
export async function decideThaiDocumentChange(actor: WorkContext, id: string, input: z.input<typeof thaiDocumentDecisionSchema>, commandId: string) { return withFinancePurchasedCommand(actor,{key:commandId,operation:`finance.thai-document.change.${input.action}`,purpose:"settle-existing",capability:"finance.tax"},tx=>documentService(tx).decideThaiDocumentChange(actor, id, input, commandId)); }
function documentService(provided?: SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined = provided ? Promise.resolve(provided) : undefined;
    let currentActor: WorkContext | undefined;
    const db = (actor: WorkContext) => pending ??= holdingResources(actor.holdingId).then(r => r.write);
    const issues = new Map<string, Awaited<ReturnType<typeof prepareThaiDocumentIssue>>>();
    return createThaiDocuments({ error: (...args) => new ApiError(...args), authorizeTax: requireCompanyTaxAuthority, ready: async (actor) => { currentActor = actor; await db(actor); }, now: Date.now, htmlDigest: html => createHash('sha256').update(html, 'utf8').digest('hex'), digest: taxSourceDigest, sequence: async (actor, kind, year) => Number(await nativeFinanceReadScalarFirst<number>('finance_rd_thai_document_sequence', [actor.companyId, kind, year], await db(actor), 'last_number') ?? 0), replay: async (actor, key, operation, id, input) => replayCommand(await db(actor), actor, key, operation, id, input), reviewedIdentity: async (actor, id, partyId, date) => reviewedTaxIdentity(await db(actor), actor, id, partyId, date), invoiceLines: async (companyId, id, revision) => salesInvoiceLines(await pending!, currentActor!, companyId, id, revision), prepareIssue: async (actor, input) => { const issue = await prepareThaiDocumentIssue(await db(actor), actor, input); issues.set(issue.id, issue); return { id: issue.id, documentNumber: issue.documentNumber, sha256: issue.sha256, html: issue.html }; }, invoice: async (facts) => { const { invoiceId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<Record<string, string | number | null>>('finance_rd_thai_invoice_source', [invoiceId, actor.companyId], write); }, alreadyIssued: async (facts) => { const { invoiceId, actor } = facts; const write = await db(actor); return !!await nativeFinanceReadFirst('finance_rd_thai_invoice_document_exists', [invoiceId], write); }, commitTaxInvoice: async (facts) => {
            const { actor, commandId, operation, input, invoiceId, issue } = facts;
            const write = await db(actor);
            const nativeIssue = issues.get(issue!.id)!;
            return nativeFinanceCommandCommit(write, actor, commandId, operation, input, invoiceId, input.expectedVersion, { id: issue.id, documentNumber: issue.documentNumber, sha256: issue.sha256, status: "issued" }, [
                nativeFinanceGuard('finance_guard_thai_invoice_source', commandId, "invoice-source", [invoiceId, actor.companyId, input.expectedVersion]),
                nativeFinanceGuard('finance_guard_thai_single_document', commandId, "single-document", [invoiceId]), ...nativeIssue!.steps,
            ]);
        }, document: async (facts) => { const { id, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<IssuedDocument>('finance_rd_thai_document_point',[id, actor.companyId],write); }, events: async (facts) => { const { id, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_thai_document_events',[id, actor.companyId],write)).results; }, changes: async (facts) => { const { id, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_thai_document_changes',[id, actor.companyId],write)).results; }, identities: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_thai_document_identities', [actor.companyId], write)).results; }, sourcePartyId: async (facts) => { const { document, actor } = facts; const write = await db(actor); return nativeFinanceReadScalarFirst<string>(document.payment_id ? 'finance_rd_thai_party_from_payment' : 'finance_rd_thai_party_from_invoice',[document.payment_id ?? document.invoice_id, actor.companyId],write,"party_id"); }, exportDocument: async (facts) => {
            const { id, actor } = facts;
            const write = await db(actor);
            return nativeFinanceReadFirst<{
                export_html: string;
                export_sha256: string;
                document_number: string;
            }>('finance_rd_thai_document_export', [id, actor.companyId], write);
        }, originalForChange: async (facts) => { const { documentId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<IssuedDocument>('finance_rd_thai_document_point',[documentId, actor.companyId],write); }, sourcePartyForChange: async (facts) => {
            const { original, actor } = facts;
            const write = await db(actor);
            return nativeFinanceReadFirst<{
                party_id: string;
            }>(original.payment_id ? 'finance_rd_thai_party_from_payment' : 'finance_rd_thai_party_from_invoice',[original.payment_id ?? original.invoice_id, actor.companyId],write);
        }, commitDocumentChange: async (facts) => {
            const { actor, commandId, input, id, payer, payee, documentId, source, now } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, commandId, "finance.thai-document.change.prepare", input, id, 1, { id, status: "draft", version: 1 }, 'collab_thai_doc_change_insert', [id, actor.companyId, documentId, payer.id, payee.id, input.issueDate, input.reason, taxSourceDigest(source), JSON.stringify(source), actor.userId, now, now], [
                ...taxIdentityGuards(write, actor, commandId, [payer, payee]),
                nativeFinanceGuard('finance_guard_thai_document_active',commandId,"current-document",[documentId]),
            ]);
        }, pendingChange: async (facts) => { const { id, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<Record<string, string | number | null>>('finance_rd_thai_document_change_row',[id, actor.companyId],write); }, originalForDecision: async (facts) => { const { change, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<IssuedDocument>('finance_rd_thai_document_point',[change.document_id, actor.companyId],write); }, financialSourceForDecision: async (facts) => {
            const { original, actor } = facts;
            const write = await db(actor);
            return nativeFinanceReadFirst<{
                party_id: string;
                status: string;
            }>(original.payment_id ? 'finance_rd_thai_party_status_payment' : 'finance_rd_thai_party_status_invoice',[original.payment_id ?? original.invoice_id, actor.companyId],write);
        }, commitDocumentDecision: async (facts) => {
            const { actor, commandId, operation, input, id, status, issue, original, now } = facts;
            const write = await db(actor);
            const nativeIssue = issue ? issues.get(issue.id)! : null;
            const guards = [nativeFinanceGuard('finance_guard_thai_change_draft_version',commandId,'amendment',[id, actor.companyId, input.expectedVersion]), nativeFinanceGuard('finance_guard_thai_document_active',commandId,'current-document',[original.id])];
            if (issue)
                guards.push(nativeFinanceGuard(original.payment_id ? 'finance_guard_thai_payment_settled' : 'finance_guard_thai_invoice_posted',commandId,'financial-source',[original.payment_id ?? original.invoice_id, actor.companyId]));
            return nativeFinanceCommandCommit(write, actor, commandId, operation, input, id, input.expectedVersion + 1, { id, status, version: input.expectedVersion + 1, replacementDocumentId: issue?.id ?? null }, [
                ...guards, ...(nativeIssue?.steps ?? []),
                ...(issue ? [await nativeFinanceThaiDocuments(write, actor.companyId).eventSupersede([`thai-supersede-${commandId}`, original.id, actor.companyId, issue.id, input.reason, actor.userId, commandId, now])] : []),
                await nativeFinanceThaiDocuments(write, actor.companyId).changeDecision([status, issue?.id ?? null, actor.userId, input.reason, now, now, id]),
            ]);
        } });
}
