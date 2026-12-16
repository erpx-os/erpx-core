import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import {nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceGuard} from './native-finance-read';
import { createAccruals } from '@erpx/finance-server/application/accruals';
import { accrualScheduleSchema, accrualScheduleDecisionSchema, accrualRunPostSchema, type AccrualRow } from '@erpx/finance-server/domain/accruals';
import "server-only";
import { z } from "zod";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export { accrualScheduleSchema, accrualScheduleDecisionSchema, accrualRunPostSchema } from '@erpx/finance-server/domain/accruals';
async function hash(value: unknown) { const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(JSON.stringify(value))); return Array.from(new Uint8Array(bytes), byte => byte.toString(16).padStart(2, "0")).join(""); }
export async function accrualSchedulePage(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>accrualService(db).accrualSchedulePage(actor)); }
export async function createAccrualSchedule(actor: WorkContext, input: z.infer<typeof accrualScheduleSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.accrual.create",purpose:"new-work"},tx=>accrualService(tx).createAccrualSchedule(actor, input, key)); }
export async function decideAccrualSchedule(actor: WorkContext, scheduleId: string, input: z.infer<typeof accrualScheduleDecisionSchema>, action: "approve" | "cancel", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.accrual.${action}`,purpose:"settle-existing"},tx=>accrualService(tx).decideAccrualSchedule(actor, scheduleId, input, action, key)); }
export async function prepareAccrualRun(actor: WorkContext, scheduleId: string, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.accrual.prepare",purpose:"settle-existing"},tx=>accrualService(tx).prepareAccrualRun(actor, scheduleId, key)); }
export async function postAccrualRun(actor: WorkContext, runId: string, input: z.infer<typeof accrualRunPostSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.accrual.post",purpose:"settle-existing"},tx=>accrualService(tx).postAccrualRun(actor, runId, input, key)); }
/** Read by ID independently of the register's page limits. */
export async function accrualRecordDetail(actor: WorkContext, kind: "schedule" | "run", id: string) { return withFinancePurchasedRead(actor,db=>accrualService(db).accrualRecordDetail(actor, kind, id)); }
function accrualService(provided?:SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined;
    const db = (actor: WorkContext) => provided ? Promise.resolve(provided) : pending ??= holdingResources(actor.holdingId).then(r => r.write);
    return createAccruals({ error: (...args) => new ApiError(...args), permission: requirePermission, ready: async (actor) => { await db(actor); }, now: Date.now, hash, replay: async (actor, key, operation, id, input) => replayCommand(await db(actor), actor, key, operation, id, input), schedules: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<AccrualRow>('finance_rd_accrual_schedule_rows',[actor.companyId],write)).results; }, runs: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<AccrualRow>('finance_rd_accrual_run_rows',[actor.companyId],write)).results; }, activeAccounts: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<AccrualRow>('finance_rd_active_account_list',[actor.companyId],write)).results; }, accounts: async (facts) => { const { actor, input } = facts; const write = await db(actor); return (await nativeFinanceReadAll<{
            id: string;
            chart_id: string;
            currency: string;
            status: string;
            base_currency: string;
        }>('finance_rd_accrual_account_pair',[input.debitAccountId,input.creditAccountId,actor.companyId],write)).results; }, commitCreateAccrualSchedule: async (facts) => {
            const { actor, key, input, id, result, total, now, count } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, "finance.accrual.create", input, id, 1, result, 'collab_accrual_schedule', [id, actor.companyId, input.description, input.debitAccountId, input.creditAccountId, input.currency, total, input.startDate, input.endDate, input.startDate, input.frequency, actor.userId, now, now, `accrual-event-${key}`, id, actor.companyId, "created", actor.userId, "Schedule prepared for independent approval", JSON.stringify({ totalMinor: total, periodCount: count, frequency: input.frequency }), now]);
        }, scheduleDecisionRow: async (facts) => { const { scheduleId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<Record<string, string | number | null>>('finance_rd_accrual_schedule_point',[scheduleId, actor.companyId], write); }, commitDecideAccrualSchedule: async (facts) => {
            const { actor, key, action, input, scheduleId, version, status, row, now } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, `finance.accrual.${action}`, input, scheduleId, version, { id: scheduleId, status, version }, 'collab_accrual_schedule_decision', [status, status, actor.userId, now, scheduleId, `accrual-event-${key}`, scheduleId, actor.companyId, action === "approve" ? "approved" : "cancelled", actor.userId, version, input.reason, JSON.stringify({ status }), now], [
                nativeFinanceGuard('finance_guard_accrual_schedule_version', key, "schedule-version", [scheduleId, actor.companyId, input.expectedVersion, row.status]),
            ]);
        }, schedule: async (facts) => { const { scheduleId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<Record<string, string | number | null>>('finance_rd_accrual_schedule_point',[scheduleId, actor.companyId], write); }, openPeriod: async (facts) => { const { actor, periodStart, periodEndValue } = facts; const write = await db(actor); return nativeFinanceReadFirst<{
            id: string;
        }>('finance_rd_accrual_open_periods',[actor.companyId, periodStart, periodEndValue], write); }, existingRun: async (facts) => { const { scheduleId, periodStart, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<AccrualRow>('finance_rd_accrual_existing_run',[scheduleId, periodStart], write); }, chart: async (facts) => { const { schedule, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<{
            chart_id: string;
        }>('finance_rd_active_account_chart_id',[schedule.debit_account_id, actor.companyId], write); }, commitPrepareAccrualRun: async (facts) => {
            const { actor, key, scheduleId, runId, result, schedule, journalId, chart, period, number, periodEndValue, periodStart, now, amount, sourceHash } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, "finance.accrual.prepare", { scheduleId }, runId, 1, result, 'collab_accrual_run_prepare', [journalId, actor.companyId, chart.chart_id, period.id, number, periodEndValue, schedule.currency, 1000000, "accrual_schedule", runId, `Accrual · ${schedule.description} · ${periodStart} to ${periodEndValue}`, actor.userId, now, now, `${journalId}-0`, journalId, schedule.debit_account_id, schedule.description, amount, 0, amount, 0, "{}", `${journalId}-1`, journalId, schedule.credit_account_id, schedule.description, 0, amount, 0, amount, "{}", runId, scheduleId, actor.companyId, periodStart, periodEndValue, amount, schedule.currency, journalId, Number(schedule.version), sourceHash, actor.userId, now, now, `accrual-event-${key}`, scheduleId, runId, actor.companyId, "prepared", actor.userId, Number(schedule.version), 1, "Prepare period accrual", JSON.stringify({ periodStart, periodEnd: periodEndValue, amountMinor: amount, sourceHash }), now], [
                nativeFinanceGuard('finance_guard_accrual_schedule_active', key, "schedule-version", [scheduleId, actor.companyId, schedule.version]),
            ]);
        }, run: async (facts) => { const { runId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<Record<string, string | number | null>>('finance_rd_accrual_run_row',[runId, actor.companyId], write); }, commitPostAccrualRun: async (facts) => {
            const { actor, key, input, runId, version, row, now, next, complete } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, "finance.accrual.post", input, runId, version, { id: runId, status: "posted", version, journalId: row.journal_id }, 'collab_accrual_run_post', [actor.userId, now, now, row.journal_id, actor.userId, now, runId, next, complete, now, row.schedule_id, row.schedule_version, `accrual-event-${key}`, row.schedule_id, runId, actor.companyId, "posted", actor.userId, Number(row.schedule_version) + 1, version, input.reason, JSON.stringify({ journalId: row.journal_id, periodStart: row.period_start, periodEnd: row.period_end, amountMinor: row.amount_minor }), now], [
                nativeFinanceGuard('finance_guard_accrual_run_prepared', key, "run-version", [runId, actor.companyId, input.expectedVersion, row.schedule_version]),
                nativeFinanceGuard('finance_guard_accrual_period_open', key, "period-open", [row.period_id, actor.companyId]),
            ]);
        }, scheduleDetail: async (facts) => { const { id, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<AccrualRow>('finance_rd_accrual_schedule_detail',[id, actor.companyId], write); }, runDetail: async (facts) => { const { id, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<AccrualRow>('finance_rd_accrual_run_detail',[id, actor.companyId], write); } });
}
