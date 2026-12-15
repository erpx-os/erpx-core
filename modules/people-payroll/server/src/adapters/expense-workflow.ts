import { PP_GUARD_EXPENSE_ACCOUNTING_APPROVAL_VERSION, PP_GUARD_EXPENSE_DECISION_VERSION, PP_GUARD_EXPENSE_GL_RETURN_VERSION } from './pp-read-tail-r67-native';
import { PP_GUARD_EXPENSE_ACCOUNTING_VERSION, PP_GUARD_EXPENSE_CANCEL_VERSION, PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY, PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY_BOTH } from './pp-read-tail-r67-native';
import { nativePpStatement, nativePpGuard } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import{expensePayers,expenseWorkflowFields}from '@erpx/people-payroll-server/adapters/expense-workflow-read';
export{expensePayers,expenseWorkflowFields};

import {withExpensePurchasedCommand} from "@erpx/people-payroll-server/adapters/expense-purchases";
import { hospitalityOwnerProjectionSources as identity_accessProjectionSources } from "@erpx/identity-access-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as workflowProjectionSources } from "@erpx/workflow-server/public/hospitality-owner-projection-sources";

import { createSaveExpenseAccounting, createTransitionExpenseV2 } from "@erpx/people-payroll-server/application/expense-commands";
import { expenseCommandPort, expenseMutation } from "@erpx/people-payroll-server/adapters/expense-command-port";
/** Native Expense adapter; preserves legacy persistence and command semantics. */
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {approvalView,closeApprovals,openApproval,prepareDecision} from '@erpx/workflow-server/public/approval-planning';
import { activeStaff, notification, staffGuard } from "@erpx/operations-server/public/staff-policy";
import { expenseRoute, expenseAuthoritySnapshot } from "@erpx/people-payroll-server/adapters/expense-routing";
import {expenseRequirements} from '@erpx/people-payroll-server/adapters/expense-requirements';
import {expenseFromDatabase} from '@erpx/people-payroll-server/adapters/expense-read';
import {type ExpenseRow} from '@erpx/people-payroll-server/adapters/expense-read';
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import {decimalToMinor} from '@erpx/finance-server/public/money-primitives';

import { attachmentsV2Readable } from "@erpx/files-server/public/attachments/feature";

export const expenseAccountingSchema = z.object({
  expectedVersion: z.number().int().positive(),
  categoryAccountId: z.string().min(1),
  tax: z.string().regex(/^\d+(\.\d{1,2})?$/),
  entryDate: z.iso.date(),
  periodId: z.string().min(1),
  note: z.string().trim().max(2000).default(""),
});

const scope = (row: ExpenseRow) => ({ company_id: String(row.company_id), branch_id: row.branch_id ? String(row.branch_id) : null, department_id: row.department_id ? String(row.department_id) : null });

function originalNativeExpenseAccounting(write: SqlDatabase) {
  return createSaveExpenseAccounting({
    ...expenseCommandPort(write),
    authority: actor => expenseAuthoritySnapshot(write, actor.companyId),
    expense: (actor, id) => expenseFromDatabase(write, actor, id),
    approval: (actor, id) => approvalView(write, "expense", id, actor),
    money: decimalToMinor,
    async prepareAccounting(actor, key, id, input, row, view, capturedAuthority, tax, net) {
      const authoritySnapshot = capturedAuthority as Awaited<ReturnType<typeof expenseAuthoritySnapshot>>;
      const now = Date.now();
      return expenseMutation({ id, version: input.expectedVersion + 1 }, [
      authoritySnapshot.guard(key),
      staffGuard(write, key, actor.companyId, actor.userId),
      nativePpGuard("pp_guard_expense_accounting_independent", key, "accounting-independent", [id, actor.userId, actor.userId, actor.userId, view.instance!.id, actor.userId]),
      nativePpGuard(PP_GUARD_EXPENSE_ACCOUNTING_VERSION, key, "accounting-version", [id, actor.companyId, input.expectedVersion]),
      nativePpGuard("pp_guard_expense_accounting_authority", key, "accounting-authority", [actor.companyId, actor.assignmentId, now, now, row.branch_id, row.department_id]),
      nativePpGuard(PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY, key, "accounting-category", [input.categoryAccountId, actor.companyId, row.currency]),
      nativePpGuard("pp_guard_expense_open_period", key, "accounting-period", [input.periodId, actor.companyId, input.entryDate, input.entryDate]),
      nativePpStatement('pp_expense_workflow_stmt_1')
        .bind(
          input.categoryAccountId,
          net,
          tax,
          JSON.stringify({ ...input, preparedBy: actor.userId }),
          now,
          id,
        ),
    ]);
    },
  });
}
export async function saveExpenseAccounting(actor: WorkContext, id: string, input: z.infer<typeof expenseAccountingSchema>, key: string) {
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedCommand(write, actor, {key,purpose:"settle-existing"}, tx => nativeExpenseAccounting(tx)(actor, id, input, key));
}
function originalNativeExpenseTransitions(write: SqlDatabase) {
  return createTransitionExpenseV2({
    ...expenseCommandPort(write),
    now: Date.now,
    requirements: row => expenseRequirements(write, row),
    staff: (actor, row) => activeStaff(write, actor.companyId, String(row.claimant_user_id)),
    async route(actor, staff, row) {
      const route = await expenseRoute(write, actor.companyId, staff.user_id, [String(row.prepared_by ?? row.created_by)], false, row.request_kind === "payment" ? "payment" : "expense");
      return { steps: route.steps, blockedReason: route.blockedReason, native: route };
    },
    open: (_actor, key, id, input, staff, route) => openApproval(write, key, "expense", id, "request", staff.user_id, null, route.native as Awaited<ReturnType<typeof expenseRoute>>, input.expectedVersion + 1),
    async decision(actor, key, id, action, input) {
      const decision = await prepareDecision(write, actor, key, "expense", id, action === "approve", input.reason!, input.expectedVersion, input.override ?? false);
      return { next: decision.next, native: decision };
    },
    async prepareSubmit(actor, key, id, input, row, staff, capturedRoute, capturedOpened, now) {
      const route = capturedRoute.native as Awaited<ReturnType<typeof expenseRoute>>;
      const opened = capturedOpened as Awaited<ReturnType<typeof openApproval>>;
      return expenseMutation({
        id,
        status: "in_review",
        stage: route.steps[0].stage,
        version: input.expectedVersion + 1,
      }, [
        nativePpGuard("pp_guard_expense_draft_rejected", key, "expense-version", [id, actor.companyId, input.expectedVersion]),
        staffGuard(write, key, actor.companyId, staff.user_id),
        ...opened.statements,
        nativePpGuard(attachmentsV2Readable() ? "pp_guard_expense_receipt_v2" : "pp_guard_expense_receipt_v1", key, "receipt", [id]),
        nativePpGuard(PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY_BOTH, key, "category", [row.category_account_id, actor.companyId, row.currency, row.currency]),
        nativePpStatement('pp_expense_workflow_stmt_2')
          .bind(
            staff.person_id,
            staff.engagement_id,
            staff.branch_id,
            staff.department_id,
            route.steps[0].stage,
            now,
            now,
            id,
          ),
      ]);
    },
    async prepareCancel(actor, key, id, input, _row, now) {

      return expenseMutation({ id, status: "cancelled", version: input.expectedVersion + 1 }, await Promise.all([
        nativePpGuard(PP_GUARD_EXPENSE_CANCEL_VERSION, key, "expense-version", [id, actor.companyId, input.expectedVersion]),
        ...closeApprovals(
          write,
          key,
          "expense",
          id,
          actor.userId,
          "cancel",
          input.reason!,
          input.expectedVersion,
        ),
        nativePpStatement('pp_expense_workflow_stmt_3')
          .bind(now, input.reason, now, id),
      ]));
    },
    async prepareGlReturn(actor, key, id, input, row, now) {

      return expenseMutation({id,status:"rejected",stage:"draft",version:input.expectedVersion+1}, [
      nativePpGuard(PP_GUARD_EXPENSE_GL_RETURN_VERSION, key, "expense-version", [id, actor.companyId, input.expectedVersion]),
      nativePpStatement('pp_expense_workflow_stmt_4').bind(input.reason,now,id),
      await notification(write,scope(row),String(row.created_by),"expense",id,input.expectedVersion+1,"GL reviewer returned this claim for correction."),
    ]);
    },
    async prepareAccountingApproval(actor, key, id, input, row, capturedDecision, now) {
      const decision = capturedDecision.native as Awaited<ReturnType<typeof prepareDecision>>;
      return expenseMutation({ id, status: "approved", stage: "gl_posting", version: input.expectedVersion + 1 }, [
        nativePpGuard(PP_GUARD_EXPENSE_ACCOUNTING_APPROVAL_VERSION, key, "expense-version", [id, actor.companyId, input.expectedVersion]),
        ...decision.statements,
        nativePpStatement('pp_expense_workflow_stmt_5').bind(actor.userId, now, id),
        await notification(write, scope(row), actor.userId, "expense", id, input.expectedVersion + 1, "Accounting approved. Review Debit / Credit and post GL before payment."),
      ]);
    },
    async prepareDecision(actor, key, id, action, input, _row, capturedDecision, stage, now) {
      const decision = capturedDecision.native as Awaited<ReturnType<typeof prepareDecision>>;
      return expenseMutation({
      id,
      status: action === "reject" ? "rejected" : "in_review",
      stage,
      version: input.expectedVersion + 1,
    }, [
      nativePpGuard(PP_GUARD_EXPENSE_DECISION_VERSION, key, "expense-version", [id, actor.companyId, input.expectedVersion]),
      ...decision.statements,
      nativePpStatement('pp_expense_workflow_stmt_6')
        .bind(
          action === "reject" ? "rejected" : "in_review",
          stage,
          action === "reject" ? input.reason : null,
          now,
          id,
        ),
    ]);
    },
  });
}
function nativeExpenseAccounting(database: SqlDatabase){return (...args:Parameters<ReturnType<typeof originalNativeExpenseAccounting>>)=>withExpensePurchasedCommand(database,args[0],{key:args[3],purpose:"settle-existing"},transaction=>originalNativeExpenseAccounting(transaction)(...args));}

export function nativeExpenseTransitions(database: SqlDatabase){return (...args:Parameters<ReturnType<typeof originalNativeExpenseTransitions>>)=>withExpensePurchasedCommand(database,args[0],{key:args[4],purpose:args[2] === "submit" ? "new-work" : "settle-existing"},transaction=>originalNativeExpenseTransitions(transaction)(...args));}
