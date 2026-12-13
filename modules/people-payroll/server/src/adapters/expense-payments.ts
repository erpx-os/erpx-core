import { PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION, PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION, PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION } from './pp-read-tail-r67-native';
import { nativePpGuard, nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import{paymentDraft,paymentFromDatabase}from '@erpx/people-payroll-server/adapters/expense-payment-read';
export{paymentDraft};

import { withExpensePurchasedCommand } from "@erpx/people-payroll-server/adapters/expense-purchases";
import { hospitalityOwnerProjectionSources as filesProjectionSources } from "@erpx/files-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as identity_accessProjectionSources } from "@erpx/identity-access-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as organizationProjectionSources } from "@erpx/organization-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as workflowProjectionSources } from "@erpx/workflow-server/public/hospitality-owner-projection-sources";
import {expenseNativeEffects as filesExpenseEffects} from '@erpx/collaboration-server/public/native/native-expense-effects';

import { createRevokePaymentSlip } from "@erpx/people-payroll-server/application/expense-evidence";
import { createExpensePaymentCommands } from "@erpx/people-payroll-server/application/expense-commands";
import { expenseCommandPort, expenseMutation } from "@erpx/people-payroll-server/adapters/expense-command-port";
/** Native Expense adapter; preserves legacy persistence and command semantics. */
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import {expenseFromDatabase} from '@erpx/people-payroll-server/adapters/expense-read';
import {type ExpenseRow} from '@erpx/people-payroll-server/adapters/expenses';
import {expensePayers} from '@erpx/people-payroll-server/adapters/expense-workflow-read';

import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {prepareInvoiceSettlement} from '@erpx/commerce-server/public/commerce';
import { notification, staffGuard } from "@erpx/operations-server/public/staff-policy";
import {decimalToMinor} from '@erpx/finance-server/public/money-primitives';
import {
  attachmentsV2Enabled,
  attachmentsV2Readable,
  attachmentsV2ReadOnly,
} from "@erpx/files-server/public/attachments/feature";
import { prepareAttachmentBinding } from "@erpx/files-server/public/attachments/service";


async function preparePaymentEvidence(
  db: SqlDatabase,
  actor: WorkContext,
  id: string,
  expectedVersion: number,
  commandId: string,
  bindingType: string,
) {
  if (!attachmentsV2Enabled()) return null;
  const setIds = (await nativePeoplePayrollReadAll<{ id: string }>('people_payroll_rd_expense_payment_slip_sets',[actor.companyId,id,expectedVersion],db)).results.map((row) => row.id);
  if (!setIds.length) return null;
  return prepareAttachmentBinding(db, actor, {
    attachmentSetIds: setIds,
    bindingContract: {
      targetType: "expense_payment",
      bindingType,
      contexts: [{ purposeKey: "payment_slip", componentKind: "action", componentRef: "legacy-upload-adapter" }],
    },
    targetId: id,
    expectedTargetVersion: expectedVersion,
    commandId,
    bindingId: id,
  });
}

export const expensePaymentSchema = z.object({
  expectedVersion: z.number().int().positive(),
  date: z.iso.date(),
  amount: z.string().regex(/^\d+(\.\d{1,2})?$/),
  reference: z.string().trim().min(2).max(100),
});

export async function createExpensePayment(actor: WorkContext, id: string, expectedVersion: number, key: string) {
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedCommand(write, actor, {key,purpose:"settle-existing"}, tx => nativeExpensePayments(tx).createExpensePayment(actor, id, expectedVersion, key));
}
function paymentGuards(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  row: ExpenseRow,
) {
  const now = Date.now();
  return [
    staffGuard(db, key, actor.companyId, actor.userId),
    nativePpGuard("pp_guard_expense_payment_stage", key, "payment-stage", [row.id, actor.companyId]),
    nativePpGuard("pp_guard_expense_payment_treasury", key, "treasury-authority", [actor.assignmentId, actor.companyId, now, now, row.branch_id, row.department_id]),
    nativePpGuard("pp_guard_expense_payment_independent", key, "payment-independent", [row.id, actor.userId, actor.userId, actor.userId, actor.userId, row.id, actor.companyId, actor.userId, row.id]),
  ];
}
export async function confirmExpensePayment(actor: WorkContext, id: string, input: z.infer<typeof expensePaymentSchema>, key: string, expenseId?: string) {
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedCommand(write, actor, {key,purpose:"settle-existing"}, tx => nativeExpensePayments(tx).confirmExpensePayment(actor, id, input, key, expenseId));
}
function originalNativeExpensePaymentSlipRemoval(write: SqlDatabase) {
  return createRevokePaymentSlip({
    ...expenseCommandPort(write),
    readOnly: attachmentsV2ReadOnly,
    payment: (actor, id) => paymentFromDatabase(write, actor, id, true),
    link: (actor, id, attachmentId) => attachmentsV2Readable()
      ? nativePeoplePayrollReadAll<{ id: string; state: string; set_id: string }>('people_payroll_rd_expense_payment_link',[attachmentId,actor.companyId,id],write).then(result=>result.results[0])
      : Promise.resolve(null),
    async prepareRemoval(actor, key, id, attachmentId, expectedVersion, expense, canonical) {
      const now = Date.now();
      return expenseMutation({ id, version: expectedVersion + 1 }, [
      ...paymentGuards(write, actor, key, expense),
      nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION, key, "payment-draft-version", [id, expectedVersion]),
      nativePpGuard("pp_guard_expense_payment_slip_owner", key, "slip-owner", [attachmentId, id]),
      ...(canonical
        ? [
            nativePpGuard("pp_guard_expense_payment_draft_link", key, "canonical-slip-draft", [canonical.id]),
            await filesExpenseEffects(write).withdrawLink({at:now,actorId:actor.userId,reason:"Removed from payment preparation",linkId:canonical.id,companyId:actor.companyId}),
            await filesExpenseEffects(write).withdrawEvent({id:`attachment-event-${crypto.randomUUID()}`,companyId:actor.companyId,attachmentId:attachmentId,linkId:canonical.id,setId:canonical.set_id,actorId:actor.userId,details:JSON.stringify({ reason: "Removed from payment preparation" }),at:now}),
          ]
        : []),
      await filesExpenseEffects(write).revokeAttachment({at:now,attachmentId:attachmentId,companyId:actor.companyId}),
      nativePpStatement('pp_expense_payments_stmt_2')
        .bind(now, id),
    ]);
    },
  });
}
export async function revokePaymentSlip(actor: WorkContext, expenseId: string, id: string, attachmentId: string, expectedVersion: number, key: string) {
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedCommand(write, actor, {key,purpose:"settle-existing"}, tx => nativeExpensePaymentSlipRemoval(tx)(actor, expenseId, id, attachmentId, expectedVersion, key));
}

/** Binding accepts a native transaction as well as the holding write database. */
function originalNativeExpensePayments(write: SqlDatabase) {
  return createExpensePaymentCommands({
    ...expenseCommandPort(write),
    expense: (actor, id) => expenseFromDatabase(write, actor, id),
    payers: (_actor, row) => expensePayers(write, row),
    async preparePayment(actor, key, id, input, row) {
      const expectedVersion = input.expectedVersion, draftId = `expense-payment-${key}`, now = Date.now();
      return expenseMutation({ id, draftId, version: expectedVersion }, [
      ...paymentGuards(write, actor, key, row),
      nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION, key, "payment-claim-version", [id, actor.companyId, expectedVersion]),
      nativePpStatement('pp_expense_payments_stmt_3')
        .bind(draftId, id, actor.companyId, actor.userId, now, now),
    ]);
    },
    payment: (actor, id) => paymentFromDatabase(write, actor, id, true),
    payable: async (actor, expense) => (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_payment_claim_invoice',[expense.invoice_id,actor.companyId,expense.id],write)).results[0],
    paymentEvidence: (actor, id, version, key) => preparePaymentEvidence(write, actor, id, version, key, "expense_payment_confirmation"),
    async hasPaymentSlip(id) { return Boolean((await nativePeoplePayrollReadAll<Record<string,unknown>>(attachmentsV2Readable()?'people_payroll_rd_expense_payment_slip_exists_v2':'people_payroll_rd_expense_payment_slip_exists_v1',[id],write)).results[0]); },
    async prepareConfirmation(actor, key, id, input, expense, draft, invoice, capturedEvidence) {
      const evidence = capturedEvidence as Awaited<ReturnType<typeof preparePaymentEvidence>>;
      const prepared = await prepareInvoiceSettlement(write, actor, invoice, expense, { ...input, expectedVersion: Number(invoice.version), attachmentSetIds: [] }, key);
      const now = Date.now();
      return expenseMutation({ ...prepared.result, id: String(expense.id), draftId: id, version: input.expectedVersion + 1 }, [
      ...paymentGuards(write, actor, key, expense),
      ...(evidence?.guards ?? []),
      nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION, key, "payment-draft-version", [id, actor.companyId, input.expectedVersion]),
      evidence ? assertion(write, key, "payment-slip", "?=?", [id, id]) : nativePpGuard(attachmentsV2Readable()?"pp_guard_expense_payment_slip_exists_v2":"pp_guard_expense_payment_slip_exists_v1", key, "payment-slip", [id]),
      attachmentsV2Readable() ? nativePpGuard(attachmentsV2ReadOnly()?"pp_guard_expense_payment_unique_v2_bound":"pp_guard_expense_payment_unique_v2_draft", key, "unique-payment-slip", [actor.companyId, id]) : nativePpGuard("pp_guard_expense_payment_unique_v1", key, "unique-payment-slip", [actor.companyId, id]),
      ...prepared.steps,
      ...(evidence?.steps ?? []),
      nativePpStatement('pp_expense_payments_stmt_4')
        .bind(
          prepared.result.paymentId,
          input.date,
          decimalToMinor(input.amount),
          input.reference,
          now,
          id,
        ),
      await notification(
        write,
        {
          company_id: actor.companyId,
          branch_id: expense.branch_id ? String(expense.branch_id) : null,
          department_id: expense.department_id
            ? String(expense.department_id)
            : null,
        },
        String(expense.claimant_user_id),
        "expense",
        String(expense.id),
        Number(expense.version) + 1,
        prepared.result.outstandingMinor === 0
          ? "Your expense has been paid in full"
          : "A partial expense payment was recorded",
      ),
    ]);
    },
  });
}

function nativeExpensePaymentSlipRemoval(database: SqlDatabase){return (...args:Parameters<ReturnType<typeof originalNativeExpensePaymentSlipRemoval>>)=>withExpensePurchasedCommand(database,args[0],{key:args[5],purpose:"settle-existing"},transaction=>originalNativeExpensePaymentSlipRemoval(transaction)(...args));}

function nativeExpensePayments(database:SqlDatabase){return {
 createExpensePayment:(...args:Parameters<ReturnType<typeof originalNativeExpensePayments>["createExpensePayment"]>)=>withExpensePurchasedCommand(database,args[0],{key:args[3],purpose:"settle-existing"},transaction=>originalNativeExpensePayments(transaction).createExpensePayment(...args)),
 confirmExpensePayment:(...args:Parameters<ReturnType<typeof originalNativeExpensePayments>["confirmExpensePayment"]>)=>withExpensePurchasedCommand(database,args[0],{key:args[3],purpose:"settle-existing"},transaction=>originalNativeExpensePayments(transaction).confirmExpensePayment(...args))
};}
