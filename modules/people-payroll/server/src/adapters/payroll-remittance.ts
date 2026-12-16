import { nativePpLock } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { PP_LOCK_PAYROLL_RUN_COMPANY_ROW } from './pp-lock-tail-r68-native';
import { withPayrollPurchasedCommand, withPayrollPurchasedRead } from "@erpx/people-payroll-server/adapters/payroll-purchases";
import { nativePeopleBatchC } from '@erpx/collaboration-server/public/native/native-people-batch-c';
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { holdingResources, runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativePpLedgerCommit} from './native-people-payroll-commit';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {nativePpGuard} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import { assertStatutoryRunReady } from "@erpx/people-payroll-server/adapters/payroll-statutory";
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { payrollRemittanceSources } from '@erpx/finance-server/public/payroll-remittance-sources';
import { payrollRemittanceSchema } from '@erpx/people-payroll-server/domain/payroll-remittance';
import { createPayrollRemittanceApplication, type PayrollRemittanceRepository } from '@erpx/people-payroll-server/application/payroll-remittance';
export { payrollRemittanceSchema } from '@erpx/people-payroll-server/domain/payroll-remittance';
function application(provided?: SqlDatabase) {
    let database = provided!;
    const repository: PayrollRemittanceRepository<SqlStatement> = { postedRun(...args) { return payrollRemittanceSources(database).postedRun(...args); },
        credits(...args) { return payrollRemittanceSources(database).credits(...args); },
        remitted(id: string, kind: "withholding_tax" | "social_security") {
            return nativePeoplePayrollReadAll<{
                amount_minor: number;
            }>('people_payroll_rd_statutory_remitted', [id, kind], database).then(result => result.results[0] ?? null);
        },
        bankTransaction(...args) { return payrollRemittanceSources(database).bankTransaction(...args); },
        bankAccount(...args) { return payrollRemittanceSources(database).bankAccount(...args); },
        periods(...args) { return payrollRemittanceSources(database).periods(...args); },
        lockRun(runId: string, companyId: string) { return nativePpLock(PP_LOCK_PAYROLL_RUN_COMPANY_ROW, [runId, companyId]); },
        guard8(key: string, value: "payroll-posted", runId: string, companyId: string, expectedRunVersion: number) { return nativePpGuard('pp_guard_payroll_run_posted',key,value,[runId,companyId,expectedRunVersion]); },
        guard9(...args) { return payrollRemittanceSources(database).guard9(...args); },
        guard10(...args) { return payrollRemittanceSources(database).guard10(...args); },
        insertRemittance(remittanceId: string, companyId: string, runId: string, kind: "withholding_tax" | "social_security", amountMinor: number, accountId: string, bankAccountId: string, bankTransactionId: string, id: string, bankReference: string, userId: string, now: number) {
            return nativePeopleBatchC(database).remittance({companyId,values:[remittanceId, companyId, runId, kind, amountMinor, accountId, bankAccountId, bankTransactionId, id, bankReference, userId, now]});
        },
        matchBank(...args) { return payrollRemittanceSources(database).matchBank(...args); } };
    const ports = { repository, clock: { now: Date.now }, production: async () => (await runtimeEnv()).ERPX_ENVIRONMENT === 'production', authorize: requirePermission, prepare: async (holding: string) => { database = provided ?? (await holdingResources(holding)).write; }, commands: { replay: <Result = Record<string, unknown>>(...args: Parameters<import("@erpx/people-payroll-server/application/payroll-statutory").PayrollStatutoryCommands<SqlStatement>['replay']>) => replayCommand<Result>(database, ...args), commit: <Result>(actor: WorkContext, key: string, operation: string, input: unknown, id: string, version: number, result: Result, effects: SqlStatement[]) => nativePpLedgerCommit(database, actor, key, operation, input, id, version, result, effects) }, statutoryReady: (id: string) => assertStatutoryRunReady(database, id), journal: (...args: Parameters<import("@erpx/people-payroll-server/application/payroll-remittance").PayrollRemittancePorts<SqlStatement>['journal']>) => prepareJournal(database, ...args) };
    return createPayrollRemittanceApplication(ports);
}
async function invoke<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
export async function getPayrollLiabilities(actor: WorkContext, runId: string) { return withPayrollPurchasedRead(actor, tx => invoke(() => application(tx).getPayrollLiabilities(actor, runId))); }
export async function remitPayrollLiability(actor: WorkContext, runId: string, input: z.infer<typeof payrollRemittanceSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "payroll.liability.remit", purpose: "settle-existing" }, tx => invoke(() => application(tx).remitPayrollLiability(actor, runId, input, key))); }
