import { nativePpGuard, nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { expenseDecisions, expensePeopleOptions } from './pp-read-tail-r66-native';
import { ppRd25ByIdCompany } from './pp-read-tail-r25-sources';
import { PP_GUARD_EXPENSE_APPROVED_VERSION, PP_GUARD_EXPENSE_CANCEL_VERSION, PP_GUARD_EXPENSE_DRAFT_REJECTED, PP_GUARD_EXPENSE_POSTED_VERSION, PP_GUARD_EXPENSE_REVIEW_VERSION } from './pp-read-tail-r67-native';
import{canAccountExpenses,canPostExpenses,listExpenses,getExpense,expenseFromDatabase,canEditExpense,canReviewExpense,type ExpenseRow}from '@erpx/people-payroll-server/adapters/expense-read';
export{canAccountExpenses,canPostExpenses,listExpenses,getExpense,canEditExpense,canReviewExpense};
export type{ExpenseRow};
import {requireExpensePortUnit} from "@erpx/people-payroll-server/adapters/expense-purchases";

import {withExpensePurchasedCommand, withExpensePurchasedRead} from "@erpx/people-payroll-server/adapters/expense-purchases";
import { workflowDecisionEffects } from "@erpx/workflow-server/public/decision-effects";
import { hospitalityOwnerProjectionSources as commerceProjectionSources } from "@erpx/commerce-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as identity_accessProjectionSources } from "@erpx/identity-access-server/public/hospitality-owner-projection-sources";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import { hospitalityOwnerProjectionSources as workflowProjectionSources } from "@erpx/workflow-server/public/hospitality-owner-projection-sources";
import {expenseNativeEffects as filesExpenseEffects} from '@erpx/collaboration-server/public/native/native-expense-effects';
import { expenseNativeEffects as financeExpenseEffects } from "@erpx/finance-server/public/expense-native-effects";
import { createExpenseDetail, createExpenseOptions } from "@erpx/people-payroll-server/application/expense-projections";
import { authorizeExpenseReversal, createTransitionExpense, createPrepareExpensePosting, createReverseExpense } from "@erpx/people-payroll-server/application/expense-lifecycle";

import { createRevokeExpenseAttachment } from "@erpx/people-payroll-server/application/expense-evidence";
import { createPostExpense } from "@erpx/people-payroll-server/application/expense-commands";
import { expenseCommandPort, expenseMutation, expenseStatements } from "@erpx/people-payroll-server/adapters/expense-command-port";
/** Native Expense adapter; preserves legacy persistence and command semantics. */
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { hasPermission } from "@erpx/platform-contracts/permissions";

import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import { canManagePeople } from "@erpx/people-payroll-server/public/people-directory";
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {departmentRoute} from '@erpx/organization-server/public/department-authority-reads';

import { staffGuard } from "@erpx/operations-server/public/staff-policy";
import {approvalView,openApproval,prepareDecision,closeApprovals} from '@erpx/workflow-server/public/approval-planning';

import { expensePayers } from '@erpx/people-payroll-server/adapters/expense-workflow-read';
import {nativeExpenseTransitions} from '@erpx/people-payroll-server/adapters/expense-workflow';
import {
  attachmentsV2Readable,
  attachmentsV2ReadOnly,
} from "@erpx/files-server/public/attachments/feature";
export {
  expenseDraftSchema,
  expenseUpdateSchema,
  saveExpenseDraft as saveExpense,
} from "@erpx/people-payroll-server/adapters/expense-drafts";

export const expenseDecisionSchema = z.object({
  expectedVersion: z.number().int().positive(),
  reason: z.string().trim().min(3).max(2000),
  override: z.boolean().default(false),
});
export const expensePostSchema = z.object({
  expectedVersion: z.number().int().positive(),
  periodId: z.string().min(1),
  entryDate: z.iso.date(),
});
export const expenseVersionSchema = z.object({
  expectedVersion: z.number().int().positive(),
});

/** Bind persistence, visibility and actor once, including transaction-owned reads. */

/** Bound owner read reused by commands inside their caller's transaction. */

function originalNativeExpenseDetail(write: SqlDatabase) {
  return createExpenseDetail({
    expense: (actor, id) => expenseFromDatabase(write, actor, id),
    async attachments(_actor, id) { return (await nativePeoplePayrollReadAll<ExpenseRow>(attachmentsV2Readable()?'people_payroll_rd_expense_attachments_claim_v2':'people_payroll_rd_expense_attachments_claim_v1',[id],write)).results; },
    async history(actor, id, expense) { return (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_history',[actor.companyId,id,expense.invoice_id],write)).results; },
    async payments(_actor, expense) { return (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_payments',[expense.invoice_id],write)).results; },
    async decisions(actor, id) { return (await expenseDecisions<ExpenseRow>(write, actor.companyId, id)).results; },
    async paymentDrafts(actor, id) { return (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_payment_drafts',[id,actor.companyId],write)).results; },
    async paymentAttachments(actor, id) { return (await nativePeoplePayrollReadAll<ExpenseRow>(attachmentsV2Readable()?(attachmentsV2ReadOnly()?'people_payroll_rd_expense_attachments_payment_bound':'people_payroll_rd_expense_attachments_payment_draft'):'people_payroll_rd_expense_attachments_payment_v1',[id,actor.companyId],write)).results; },
    approval: (actor, id) => approvalView(write, "expense", id, actor),
  });
}
export async function expenseDetail(actor: WorkContext, id: string, provided?: SqlDatabase) {
  const write = provided ?? (await holdingResources(actor.holdingId)).write;
  return withExpensePurchasedRead(write, actor, tx => nativeExpenseDetail(tx)(actor, id));
}
function originalNativeExpenseOptions(write: SqlDatabase) {
  return createExpenseOptions({
    async people(actor) { return (await expensePeopleOptions<ExpenseRow>(write, actor.companyId, actor.userId, actor.branchId, actor.departmentId, canManagePeople(actor) ? 1 : 0)).results; },
    async accounts(actor) { return (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_accounts',[actor.companyId],write)).results; },
    async periods(actor) { return (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_open_periods',[actor.companyId,actor.companyId,actor.assignmentId,Date.now(),Date.now()],write)).results; },
    async payees(actor) { return (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_payees',[actor.companyId],write)).results; },
  });
}
export async function expenseOptions(actor: WorkContext) {
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedRead(write, actor, tx => nativeExpenseOptions(tx)(actor));
}
function independentClaimant(
  key: string,
  id: string,
  actor: WorkContext,
) {
  return nativePpGuard(
    "pp_guard_expense_independent_claimant",
    key,
    "independent-claimant",
    [id, actor.userId],
  );
}
function versionGuard(
  key: string,
  id: string,
  actor: WorkContext,
  version: number,
  kind: string,
) {
  return nativePpGuard(kind, key, "expense-version", [id, actor.companyId, version]);
}
function originalNativeExpenseLifecycle(write: SqlDatabase) {
  return createTransitionExpense({
    ...expenseCommandPort(write),
    expense: async (actor, id, override) => override ? (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_by_id',[id,actor.companyId],write)).results[0] : expenseFromDatabase(write, actor, id),
    current: (actor, row, action, input, key) => nativeExpenseTransitions(write)(actor, row, action, input, key),
    async canOverride(actor, id) { return (await approvalView(write, "expense", id, actor)).canOverride; },
    async decision(actor, id, action, input, key) {
      const native = await prepareDecision(write, actor, key, "expense", id, action === "approve", input.reason ?? "", input.expectedVersion, input.override);
      return { final: native.final, native };
    },
    async prepareLegacy(actor, id, row, action, input, key, capturedDecision, capturedRoute, capturedOpened, status) {
      const decision = capturedDecision?.native as Awaited<ReturnType<typeof prepareDecision>> | null;
      const route = capturedRoute?.native as Awaited<ReturnType<typeof departmentRoute>> | null;
      const opened = capturedOpened as Awaited<ReturnType<typeof openApproval>> | null;
      const review = action === "approve" || action === "reject", operation = `expense.${action}`, now = Date.now();
      const steps = [
    versionGuard(
      key,
      id,
      actor,
      input.expectedVersion,
      review
        ? PP_GUARD_EXPENSE_REVIEW_VERSION
        : action === "cancel"
          ? PP_GUARD_EXPENSE_CANCEL_VERSION
          : PP_GUARD_EXPENSE_DRAFT_REJECTED,
    ),
    ...(opened?.statements ?? []),
    ...(decision?.statements ?? []),
    ...(action === "cancel"
      ? closeApprovals(
          write,
          key,
          "expense",
          id,
          actor.userId,
          "cancel",
          input.reason ?? "",
          input.expectedVersion,
        )
      : []),
    ...(action === "submit"
      ? [
          staffGuard(write, key, actor.companyId, String(row.claimant_user_id)),
          nativePpGuard(attachmentsV2Readable()?"pp_guard_expense_receipt_v2":"pp_guard_expense_receipt_v1", key, "receipt", [id]),
          nativePpGuard("pp_guard_expense_required_inputs", key, "required-inputs", [id]),
        ]
      : []),
    ...(route
      ? [
          nativePpStatement('pp_expenses_stmt_1')
            .bind(route.scope.branch_id, route.scope.department_id, id),
        ]
      : []),
    nativePpStatement('pp_expenses_stmt_2')
      .bind(
        status,
        action,
        now,
        action,
        actor.userId,
        action,
        action === "reject" || action === "cancel"
          ? (input.reason ?? null)
          : null,
        action,
        now,
        now,
        id,
      ),
    ...(review ? [independentClaimant(key, id, actor)] : []),
    ...(action !== "submit"
      ? [
          nativePpStatement('pp_expenses_stmt_3')
            .bind(
              crypto.randomUUID(),
              id,
              key,
              action,
              actor.userId,
              input.expectedVersion,
              input.reason!,
              now,
            ),
          workflowDecisionEffects(write).appendReviewedDecision({
            id: crypto.randomUUID(),
            commandId: key,
            recordId: id,
            action: operation,
            actorId: actor.userId,
            assignmentId: actor.assignmentId,
            reviewedVersion: input.expectedVersion,
            inputDigest: await sha256(JSON.stringify(input)),
            createdAt: now
          }),
        ]
      : []),
  ];
      return expenseMutation({
      id,
      status: action === "cancel" ? "cancelled" : status,
      version: input.expectedVersion + 1,
    }, await Promise.all(steps));
    },
  });
}
export async function transitionExpense(actor: WorkContext, id: string, action: "submit" | "approve" | "reject" | "cancel", input: { expectedVersion: number; reason?: string; override?: boolean }, key: string) {
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedCommand(write, actor, {key,purpose:action === "submit" ? "new-work" : "settle-existing"}, tx => nativeExpenseLifecycle(tx)(actor, id, action, input, key));
}
function originalNativeExpenseReceiptRemoval(write: SqlDatabase) {
  return createRevokeExpenseAttachment({
    ...expenseCommandPort(write),
    readOnly: attachmentsV2ReadOnly,
    expense: (actor, id) => expenseFromDatabase(write, actor, id),
    link: (actor, id, attachmentId) => attachmentsV2Readable()
      ? nativePeoplePayrollReadAll<{ id: string; state: string; set_id: string }>('people_payroll_rd_expense_claim_link',[attachmentId,actor.companyId,id],write).then(result=>result.results[0])
      : Promise.resolve(undefined),
    draftLink: (actor, id, attachmentId) => attachmentsV2Readable()
      ? nativePeoplePayrollReadAll<{ id: string; set_id: string }>('people_payroll_rd_expense_claim_link_draft',[attachmentId,actor.companyId,id],write).then(result=>result.results[0])
      : Promise.resolve(null),
    async prepareRemoval(actor, key, id, attachmentId, expectedVersion, expense, canonical) {
      const now = Date.now();
      return expenseMutation({ id, status: expense.status, version: expectedVersion + 1 }, [
      versionGuard(key, id, actor, expectedVersion, PP_GUARD_EXPENSE_DRAFT_REJECTED),
      nativePpGuard("pp_guard_expense_claim_slip_owner", key, "receipt", [attachmentId, id]),
      ...(canonical
        ? [
            nativePpGuard("pp_guard_expense_claim_draft_link", key, "canonical-receipt-draft", [canonical.id]),
            await filesExpenseEffects(write).withdrawLink({at:now,actorId:actor.userId,reason:"Removed from expense preparation",linkId:canonical.id,companyId:actor.companyId}),
            await filesExpenseEffects(write).withdrawEvent({id:`attachment-event-${crypto.randomUUID()}`,companyId:actor.companyId,attachmentId:attachmentId,linkId:canonical.id,setId:canonical.set_id,actorId:actor.userId,details:JSON.stringify({ reason: "Removed from expense preparation" }),at:now}),
          ]
        : []),
      await filesExpenseEffects(write).revokeAttachment({at:now,attachmentId:attachmentId,companyId:actor.companyId}),
      nativePpStatement('pp_expenses_stmt_4')
        .bind(now, id),
    ]);
    },
  });
}
export async function revokeExpenseAttachment(actor: WorkContext, id: string, attachmentId: string, expectedVersion: number, key: string) {
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedCommand(write, actor, {key,purpose:"settle-existing"}, tx => nativeExpenseReceiptRemoval(tx)(actor, id, attachmentId, expectedVersion, key));
}
function originalNativeExpensePosting(write: SqlDatabase) {
  return createPostExpense({
    ...expenseCommandPort(write),
    expense: (actor, id) => expenseFromDatabase(write, actor, id),
    legacyPoster: actor => requirePermission(actor, "expense.approve"),
    async preparePosting(actor, claim, input, key) {
      const prepared = await prepareExpensePosting(write, actor, claim, input, key);
      return expenseMutation(prepared.result, prepared.steps);
    },
  });
}
export async function postExpense(actor: WorkContext, id: string, input: z.infer<typeof expensePostSchema>, key: string) {
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedCommand(write, actor, {key,purpose:"settle-existing"}, tx => nativeExpensePosting(tx)(actor, id, input, key));
}
function nativeExpensePostingPreparation(write: SqlDatabase) {
  return createPrepareExpensePosting({
    error: violation => new ApiError(violation.status, violation.code, violation.message),
    mapping: async (actor, claim) => (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_posting_mapping',[actor.companyId,claim.category_account_id,claim.currency],write)).results[0],
    async journal(actor, input, key) { const native = await prepareJournal(write, actor, input, key, "posted"); return { id: native.result.id, native }; },
    async preparePosting(actor, claim, input, key, config, total, invoice, payee, preparedJournal) {
      const journal = preparedJournal.native as Awaited<ReturnType<typeof prepareJournal>>;
      const id = String(claim.id), now = Date.now();
      const postedMoney = await financeExpenseEffects(write).preparePostedMoney(actor, {
        journalId: journal.result.id, invoiceId: invoice, transactionDate: input.entryDate,
        currency: String(claim.currency), totalMinor: total,
      });
      return expenseMutation({
      id,
      status: "posted",
      version: input.expectedVersion + 1,
      invoiceId: invoice,
      journalId: journal.result.id,
    }, [
      versionGuard(key, id, actor, input.expectedVersion, PP_GUARD_EXPENSE_APPROVED_VERSION),
      independentClaimant(key, id, actor),
      nativePpGuard("pp_guard_expense_account", key, "expense-account", [claim.category_account_id, actor.companyId]),
      nativePpGuard(attachmentsV2Readable()?"pp_guard_expense_receipt_v2":"pp_guard_expense_receipt_v1", key, "receipt", [id]),
      ...(claim.request_kind==="payment"&&claim.payee_party_id ? [nativePpGuard("pp_guard_expense_party_supplier",key,"payee",[payee,actor.companyId,claim.currency])] : [
      await financeExpenseEffects(write).retainEmployeeParty({id:payee,companyId:actor.companyId,code:`EMP-${claim.employee_id}`,name:claim.legal_name,currency:claim.currency,personId:claim.employee_id,createdAt:now,updatedAt:now}),
      nativePpGuard("pp_guard_expense_employee_payee", key, "payee", [payee, actor.companyId, claim.employee_id, claim.currency]),
      ]),
      ...journal.steps,
      await financeExpenseEffects(write).postPayableInvoice({id:invoice,companyId:actor.companyId,partyId:payee,number:`EXP-${(await sha256(id)).slice(0, 24).toUpperCase()}`,invoiceDate:input.entryDate,dueDate:input.entryDate,currency:claim.currency,subtotalMinor:claim.amount_minor,taxMinor:claim.tax_minor,totalMinor:total,outstandingMinor:total,debitAccountId:claim.category_account_id,creditAccountId:config.payable_account_id,taxAccountId:config.input_tax_account_id,expenseId:id,journalId:journal.result.id,createdBy:claim.prepared_by ?? claim.created_by,approvedBy:claim.approved_by,postedAt:now,createdAt:now,updatedAt:now}),
      ...postedMoney,
      nativePpStatement('pp_expenses_stmt_5')
        .bind(invoice, journal.result.id, now, now, id),
    ]);
    },
  });
}
export async function prepareExpensePosting(write: SqlDatabase, actor: WorkContext, claim: ExpenseRow, input: z.infer<typeof expensePostSchema>, key: string) {
  await requireExpensePortUnit(write,actor,key,"expense.post");
  const prepared = await nativeExpensePostingPreparation(write)(actor, claim, input, key);
  return { result: prepared.result, steps: expenseStatements(prepared) };
}

export const expenseReversalSchema = expensePostSchema.extend({
  reason: z.string().trim().min(3).max(2000),
});
function originalNativeExpenseReversal(write: SqlDatabase) {
  return createReverseExpense({
    ...expenseCommandPort(write),
    authorize: actor => requirePermission(actor, "expense.approve"),
    expense: (actor, id) => expenseFromDatabase(write, actor, id),
    invoice: async (actor, id, claim) => (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_payment_claim_invoice',[claim.invoice_id,actor.companyId,id],write)).results[0],
    journal: async (actor, id, claim) => (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_claim_journal',[claim.journal_id,actor.companyId,id],write)).results[0],
    async prepareReversal(actor, id, input, key, claim, invoice, journal) {
      const reversal = `expense-reversal-${key}`, now = Date.now();
      const reversalMoney = await financeExpenseEffects(write).prepareReversalMoney(actor, {
        journalId: reversal, originalJournalId: String(journal.id), transactionDate: input.entryDate,
        currency: String(journal.currency), totalMinor: Number(invoice.total_minor),
      });
      return expenseMutation({
      id,
      status: "cancelled",
      version: input.expectedVersion + 1,
      reversalJournalId: reversal,
    }, [
      versionGuard(key, id, actor, input.expectedVersion, PP_GUARD_EXPENSE_POSTED_VERSION),
      independentClaimant(key, id, actor),
      nativePpGuard("pp_guard_expense_unpaid_invoice", key, "unpaid", [invoice.id, invoice.version, invoice.id]),
      nativePpGuard(
        "pp_guard_expense_unclaimed",
        key,
        "no-export",
        [id],
      ),
      nativePpGuard("pp_guard_expense_journal_posted", key, "journal", [journal.id, journal.version]),
      nativePpGuard("pp_guard_expense_open_period", key, "period", [input.periodId, actor.companyId, input.entryDate, input.entryDate]),
      await financeExpenseEffects(write).retainReversalJournal({id:reversal,periodId:input.periodId,number:`REV-${key}`,date:input.entryDate,expenseId:id,reason:input.reason,createdBy:actor.userId,postedBy:actor.userId,postedAt:now,createdAt:now,updatedAt:now,originalJournalId:journal.id}),
      await financeExpenseEffects(write).retainReversalLines({prefix:reversal,journalId:reversal,originalJournalId:journal.id}),
      reversalMoney,
      await financeExpenseEffects(write).markJournalReversed({actorId:actor.userId,reversedAt:now,updatedAt:now,journalId:journal.id}),
      await financeExpenseEffects(write).voidExpenseInvoice({updatedAt:now,invoiceId:invoice.id}),
      nativePpStatement('pp_expenses_stmt_6')
        .bind(now, input.reason, reversal, now, id),
      nativePpStatement('pp_expenses_stmt_7')
        .bind(
          crypto.randomUUID(),
          id,
          key,
          actor.userId,
          input.expectedVersion,
          input.reason,
          now,
        ),
    ]);
    },
  });
}
export async function reverseExpense(actor: WorkContext, id: string, input: z.infer<typeof expenseReversalSchema>, key: string) {
  // Resolve resources after the same authorization used by the legacy entry.
  actor = authorizeExpenseReversal(actor, { authorize: value => requirePermission(value, "expense.approve"), error: violation => new ApiError(violation.status, violation.code, violation.message) });
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedCommand(write, actor, {key,purpose:"settle-existing"}, tx => nativeExpenseReversal(tx)(actor, id, input, key));
}

function nativeExpenseLifecycle(database: SqlDatabase){return (...args:Parameters<ReturnType<typeof originalNativeExpenseLifecycle>>)=>withExpensePurchasedCommand(database,args[0],{key:args[4],purpose:args[2] === "submit" ? "new-work" : "settle-existing"},transaction=>originalNativeExpenseLifecycle(transaction)(...args));}

function nativeExpenseReceiptRemoval(database: SqlDatabase){return (...args:Parameters<ReturnType<typeof originalNativeExpenseReceiptRemoval>>)=>withExpensePurchasedCommand(database,args[0],{key:args[4],purpose:"settle-existing"},transaction=>originalNativeExpenseReceiptRemoval(transaction)(...args));}

function nativeExpensePosting(database: SqlDatabase){return (...args:Parameters<ReturnType<typeof originalNativeExpensePosting>>)=>withExpensePurchasedCommand(database,args[0],{key:args[3],purpose:"settle-existing"},transaction=>originalNativeExpensePosting(transaction)(...args));}

function nativeExpenseReversal(database: SqlDatabase){return (...args:Parameters<ReturnType<typeof originalNativeExpenseReversal>>)=>withExpensePurchasedCommand(database,args[0],{key:args[3],purpose:"settle-existing"},transaction=>originalNativeExpenseReversal(transaction)(...args));}

function nativeExpenseDetail(database:SqlDatabase){return (...args:Parameters<ReturnType<typeof originalNativeExpenseDetail>>)=>withExpensePurchasedRead(database,args[0],async transaction=>{
 const detail=await originalNativeExpenseDetail(transaction)(...args),actor=args[0],expense=detail.expense;
 const canCancel=expense.workflow_version===2&&['posted','reimbursed','cancelled'].includes(String(expense.status))&&!!expense.invoice_id&&!!expense.journal_id&&hasPermission(actor,'expense.pay')&&expense.expense_purchase_settle_existing!==0&&(await expensePayers(transaction,expense)).includes(actor.userId)&&Boolean((await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_expense_treasury_authority',[expense.id,actor.companyId,actor.assignmentId,actor.userId],transaction)).results[0]);
 return {...detail,paymentDrafts:detail.paymentDrafts.map((draft):ExpenseRow & {can_cancel_payment:number}=>({...draft,can_cancel_payment:canCancel&&draft.native_preparation===1&&draft.status==='draft'&&draft.payment_id===null?1:0})),permittedActions:detail.permittedActions.filter(action=>['save','submit'].includes(action)?expense.expense_purchase_new_work!==0:expense.expense_purchase_settle_existing!==0)};
});}
export function nativeExpenseOptions(database:SqlDatabase){return (...args:Parameters<ReturnType<typeof originalNativeExpenseOptions>>)=>withExpensePurchasedRead(database,args[0],transaction=>originalNativeExpenseOptions(transaction)(...args));}

/** Shared-record candidates use the original two-stage native reader, before
 * their caller applies pagination. Only the owned read seam supplies IDs.
 * No decoration or legacy initialization is needed to decide visibility. */
