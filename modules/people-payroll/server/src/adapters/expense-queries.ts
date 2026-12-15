import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {withExpensePurchasedRead,expensePurchaseControls} from "@erpx/people-payroll-server/adapters/expense-purchases";
import { runtimeAppSources } from "@erpx/platform-runtime-server/public/app-native-sources";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources, runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import {expenseFromDatabase,getExpense} from '@erpx/people-payroll-server/adapters/expense-read';
import { staffSettings } from "@erpx/operations-server/public/staff-settings";
import { expenseAiStatus, queueExpenseAi } from "@erpx/people-payroll-server/adapters/expense-ai";
import { createExpensePostingPreview } from "@erpx/people-payroll-server/application/expense-posting-preview";
import { expenseJournalProjection, expensePostingAccounts } from "@erpx/finance-server/public/expense-posting-projection";
import { expensePostingConfiguration } from "@erpx/commerce-server/public/expense-posting-configuration";
import type { ExpenseRow } from '@erpx/people-payroll-server/adapters/expense-read';

export async function expensePostingPreview(actor: WorkContext, expense: ExpenseRow) {
  const {write}=await holdingResources(actor.holdingId);
  return withExpensePurchasedRead(write,actor,async database=>{
    const current=await peoplePackageEnforcementMode()==='disabled'?expense:await expenseFromDatabase(database,actor,String(expense.id));
    return createExpensePostingPreview({repository:async()=>({posted:journalId=>expenseJournalProjection(database,actor,journalId),configuration:()=>expensePostingConfiguration(database,actor.companyId),accounts:()=>expensePostingAccounts(database,actor)})})(current);
  });
}

export async function readExpenseAiStatus(actor: WorkContext, id: string, payment: string | null) {
  await getExpense(actor, id);
  const { write } = await holdingResources(actor.holdingId), env = await runtimeEnv();
  const health = await runtimeAppSources(env.CONTROL_DB).readyHeartbeat();
  return { ...await expenseAiStatus(write, actor, env, id, payment), workerReady: !!health && Date.now() - Number(health.heartbeat_at) < 45000 };
}

export async function expensePageCapabilities(actor: WorkContext) {
  const { write } = await holdingResources(actor.holdingId);
  return { canRepair: (await staffSettings(write, actor)).canManage && (await expensePurchaseControls(actor,write))?.settleExisting !== false };
}

export async function requestExpenseAi(actor: WorkContext, id: string, input: Parameters<typeof queueExpenseAi>[4], key: string) {
  await getExpense(actor, id);
  const { write } = await holdingResources(actor.holdingId), env = await runtimeEnv();
  return queueExpenseAi(write, actor, env, id, input, key);
}
