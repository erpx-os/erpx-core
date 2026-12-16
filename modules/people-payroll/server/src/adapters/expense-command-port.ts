import {requireExpensePortUnit} from "@erpx/people-payroll-server/adapters/expense-purchases";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { replayCommand } from "@erpx/workflow-server/public/commands";
import { nativePpLedgerCommit } from './native-people-payroll-commit';
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { ExpenseCommandActor, ExpenseCommandPort, ExpenseMutation } from "@erpx/people-payroll-server/application/expense-commands";

const nativeMutation = Symbol("native-expense-mutation");
type NativeMutation = { [nativeMutation]: true; statements: SqlStatement[] };

export function expenseMutation<Result extends Record<string, unknown>>(result: Result, statements: SqlStatement[]): ExpenseMutation<Result> {
  return { result, native: { [nativeMutation]: true, statements } satisfies NativeMutation };
}
export function expenseStatements(mutation: ExpenseMutation): SqlStatement[] {
  const native = mutation.native as NativeMutation;
  if (!native?.[nativeMutation]) throw new Error("NATIVE_EXPENSE_MUTATION_REQUIRED");
  return native.statements;
}

/** Each port is bound to one database/owned transaction; it never resolves runtime. */
export function expenseCommandPort<Actor extends ExpenseCommandActor = WorkContext>(database: SqlDatabase): ExpenseCommandPort<Actor> {
  return {
    replay: async (actor, key, operation, id, input) => { await requireExpensePortUnit(database, actor,key,operation); return replayCommand(database, actor, key, operation, id, input); },
    error: violation => new ApiError(violation.status, violation.code, violation.message),
    async commit(actor, key, operation, input, id, version, mutation, scope) {
      await requireExpensePortUnit(database, actor,key,operation);
      // The native ledger commit preserves guards and effect order on this
      // owned unit, then writes the caller receipt through the axum route.
      return nativePpLedgerCommit(database, actor, key, operation, input, id, version, mutation.result, expenseStatements(mutation), scope ?? actor);
    },
  };
}
