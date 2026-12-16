import {withFinancePurchasedCommand,withFinancePurchasedRead} from "@erpx/finance-server/adapters/purchase-boundary";
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceReadScalarFirst} from './native-finance-read';
import "server-only";
import {nativeFinanceLockEffect} from './native-finance-lock';
import { z } from "zod";
import { createHash } from "node:crypto";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import {snapshotMoney} from '@erpx/finance-server/public/company-money';
import { createFinanceReporting } from "@erpx/finance-server/application/reporting";
import { statementPackageSchema, reportingDecisionSchema, yearClosingSchema, type Chart, type Profile, type Account, type Package, type ReportingRow } from "@erpx/finance-server/domain/reporting";
export { statementPackageSchema, reportingDecisionSchema, yearClosingSchema, type StatementSnapshot, type StatementSet } from "@erpx/finance-server/domain/reporting";
async function revision(db: SqlDatabase, chartId: string) { return Number(await nativeFinanceReadScalarFirst<number>('finance_rd_report_revision', [chartId], db, 'revision') ?? 0); }
function sourceGuards(db: SqlDatabase, actor: WorkContext, key: string, chartId: string, profileId: string, profileVersion: number, sourceRevision: number): SqlStatement[] {
    return [
        nativeFinanceLockEffect('finance_lock_reporting_revisions_rowu', [chartId], db),
        nativeFinanceGuard('finance_guard_reporting_revision', key, "reporting-revision", [chartId, sourceRevision]),
        nativeFinanceGuard('finance_guard_reporting_profile', key, "reporting-profile", [profileId, actor.companyId, chartId, profileVersion]),
    ];
}
async function totals(db: SqlDatabase, actor: WorkContext, chartId: string, startDate: string, endDate: string) {
    return (await nativeFinanceReadAll<Account>('finance_rd_report_totals',[startDate,endDate,actor.companyId,chartId],db)).results;
}
async function sourceEvidence(db: SqlDatabase, actor: WorkContext, chartId: string, endDate: string) { return (await nativeFinanceReadAll<ReportingRow>('finance_rd_reporting_source_lines',[actor.companyId,chartId,endDate],db)).results; }
export async function reportingWorkspace(actor: WorkContext, chartId: string) { return withFinancePurchasedRead(actor,db=>nativeReporting(db).reportingWorkspace(actor,chartId)); }
export async function statementPackageDetail(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>nativeReporting(db).statementPackageDetail(actor,id)); }
export async function prepareStatementPackage(actor: WorkContext, input: z.input<typeof statementPackageSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.statement.prepare",purpose:"settle-existing"},tx=>nativeReporting(tx).prepareStatementPackage(actor,input,key)); }
export async function decideStatementPackage(actor: WorkContext, id: string, action: "issue" | "reject" | "cancel", input: z.input<typeof reportingDecisionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.statement.${action}`,purpose:"settle-existing"},tx=>nativeReporting(tx).decideStatementPackage(actor,id,action,input,key)); }
export async function statementPackageExport(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>nativeReporting(db).statementPackageExport(actor,id)); }
export async function prepareYearClosing(actor: WorkContext, input: z.input<typeof yearClosingSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.year-close.prepare",purpose:"settle-existing",capability:"finance.close"},tx=>nativeReporting(tx).prepareYearClosing(actor,input,key)); }
export async function decideYearClosing(actor: WorkContext, id: string, action: "post" | "reject" | "cancel", input: z.input<typeof reportingDecisionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.year-close.${action}`,purpose:"settle-existing",capability:"finance.close"},tx=>nativeReporting(tx).decideYearClosing(actor,id,action,input,key)); }
export async function statementSourceAccounts(actor: WorkContext, id: string, args: Record<string, string>, page = 1) { return withFinancePurchasedRead(actor,db=>nativeReporting(db).statementSourceAccounts(actor,id,args,page)); }
function nativeReporting(provided?:SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined = provided?Promise.resolve(provided):undefined;
    const journals = new Map<string, Awaited<ReturnType<typeof prepareJournal>>>(), database = () => pending!;
    return createFinanceReporting({ error: (...args) => new ApiError(...args), permission: requirePermission, ready: async (actor) => { await (pending ??= holdingResources(actor.holdingId).then(r => r.write)); }, now: Date.now, hash: bytes => createHash("sha256").update(bytes, "utf8").digest("hex"), replay: async <Result>(actor:WorkContext,key:string,op:string,id:string,input:unknown) => replayCommand<Result>(await database(), actor, key, op, id, input), chart: async (actor, chartId) => nativeFinanceReadFirst<Chart>('finance_rd_report_chart', [chartId, actor.companyId], await database()), profile: async (actor, chartId, startDate) => nativeFinanceReadFirst<Profile>('finance_rd_report_profile', [actor.companyId, chartId, startDate], await database()), revision: async (chart) => revision(await database(), chart), totals: async (actor, chart, start, end) => totals(await database(), actor, chart, start, end), evidence: async (actor, chart, end) => sourceEvidence(await database(), actor, chart, end), chartExists: async (actor, chart) => !!await nativeFinanceReadFirst<{ id: string }>('finance_rd_report_chart_exists', [chart, actor.companyId], await database()), packages: async (actor, chart) => (await nativeFinanceReadAll<Package>('finance_rd_report_package_list', [actor.companyId, chart], await database())).results, closings: async (actor, chart) => (await nativeFinanceReadAll<Package>('finance_rd_report_closing_list', [actor.companyId, chart], await database())).results, accounts: async (actor, chart) => (await nativeFinanceReadAll<Package>('finance_rd_report_account_list', [actor.companyId, chart], await database())).results, package: async (actor, id) => nativeFinanceReadFirst<Package>('finance_rd_report_package', [id, actor.companyId], await database()), statementHistory: async (id) => (await nativeFinanceReadAll<Record<string, unknown>>('finance_rd_report_statement_history', [id], await database())).results, previousPackage: async (actor, input) => nativeFinanceReadFirst('finance_rd_report_previous_package', [input.previousPackageId, actor.companyId, input.chartId, input.startDate, input.endDate], await database()), nextEdition: async (input) => Number(await nativeFinanceReadScalarFirst<number>('finance_rd_report_next_edition', [input.chartId, input.startDate, input.endDate], await database(), 'edition')), existingClosing: async (actor, input) => !!await nativeFinanceReadFirst<{ id: string }>('finance_rd_report_existing_closing', [actor.companyId, input.chartId, input.startDate, input.endDate], await database()), period: async (actor, input) => nativeFinanceReadFirst<{
            id: string;
            start_date: string;
            end_date: string;
            state: string;
        }>('finance_rd_report_period', [input.periodId, actor.companyId], await database()), equityAccount: async (actor, input, currency) => !!await nativeFinanceReadFirst<{ id: string }>('finance_rd_report_equity_account', [input.retainedEarningsAccountId, actor.companyId, input.chartId, currency], await database()), closing: async (actor, id) => nativeFinanceReadFirst<Package>('finance_rd_report_year_closing', [id, actor.companyId], await database()), prepareJournal: async (actor, input, key) => { const p = await prepareJournal(await database(), actor, input, key, "posted"); journals.set(p.result.id, p); return { result: { id: p.result.id } }; }, prepareMoney: async (actor, input) => { await snapshotMoney(await database(), actor, input); },
        commitStatement: async ({ actor, input, key, id, op, profile, sourceRevision, sourceFingerprint, snapshot, edition, now }) => {
            const write = await database();
            return nativeFinanceCommit(write, actor, key, op, input, id, 1, { id, status: "draft", version: 1, edition, sourceFingerprint }, 'collab_statement_package', [
                id, actor.companyId, input.chartId, profile.id, profile.version, input.startDate, input.endDate, input.comparativeStartDate, input.comparativeEndDate, input.previousPackageId ?? null, edition, sourceRevision, sourceFingerprint, JSON.stringify(input.presentation), JSON.stringify(input.notes), JSON.stringify(snapshot), input.reason, actor.userId, now, now,
                `statement-event-${key}`, id, actor.companyId, actor.userId, input.reason, key, now,
            ], [
                ...sourceGuards(write, actor, key, input.chartId, profile.id, profile.version, sourceRevision),
                nativeFinanceGuard('finance_guard_statement_edition_new', key, "statement-edition", [input.chartId, input.startDate, input.endDate, edition]),
            ]);
        }, commitStatementDecision: async ({ actor, id, action, input, key, op, row, html, sha256, now, status, next }) => {
            const write = await database();
            return nativeFinanceCommit(write, actor, key, op, input, id, next, { id, status, version: next, edition: Number(row.edition), sha256 }, 'collab_statement_package_decision', [
                status, actor.userId, input.reason, now, html, sha256, now, id,
                `statement-event-${key}`, id, actor.companyId, status, actor.userId, next, input.reason, key, now,
            ], [
                ...(action === "issue" ? sourceGuards(write, actor, key, String(row.chart_id), String(row.profile_id), Number(row.profile_version), Number(row.source_revision)) : []),
                nativeFinanceGuard('finance_guard_statement_package_draft_version',key,"statement-version",[id, actor.companyId, input.expectedVersion]),
            ]);
        }, commitYearClosing: async ({ actor, input, key, id, op, profile, sourceRevision, sourceFingerprint, snapshot, profit, now }) => {
            const write = await database();
            return nativeFinanceCommit(write, actor, key, op, input, id, 1, { id, status: "draft", version: 1, profitMinor: profit, sourceFingerprint }, 'collab_year_closing', [
                id, actor.companyId, input.chartId, profile.id, profile.version, input.startDate, input.endDate, input.periodId, input.retainedEarningsAccountId, sourceRevision, sourceFingerprint, JSON.stringify(snapshot), profit, input.reason, actor.userId, now, now,
                `year-closing-event-${key}`, id, actor.companyId, actor.userId, input.reason, key, now,
            ], [
                ...sourceGuards(write, actor, key, input.chartId, profile.id, profile.version, sourceRevision),
                nativeFinanceGuard('finance_guard_earlier_periods_closed',key,"earlier-periods",[actor.companyId, input.periodId, input.endDate, input.startDate]),
                nativeFinanceGuard('finance_guard_year_draft_journals', key, "year-drafts", [actor.companyId, input.chartId, input.startDate, input.endDate]),
            ]);
        }, commitClosingDecision: async ({ actor, id, action, input, key, op, row, now, status, next, journalId }) => {
            const write = await database();
            const journal = journalId ? journals.get(journalId)! : null;
            return nativeFinanceCommit(write, actor, key, op, input, id, next, { id, status, version: next, profitMinor: Number(row.profit_minor), journalId: journal?.result.id ?? null }, 'collab_year_closing_decision', [status, journal?.result.id ?? null, actor.userId, input.reason, now, now, id, `year-closing-event-${key}`, id, actor.companyId, status, actor.userId, next, input.reason, key, now], [
                ...(action === "post" ? sourceGuards(write, actor, key, String(row.chart_id), String(row.profile_id), Number(row.profile_version), Number(row.source_revision)) : []),
                nativeFinanceGuard('finance_guard_year_closing_draft_version',key,"closing-version",[id, actor.companyId, input.expectedVersion]),
                ...(action === "post" ? [nativeFinanceGuard('finance_guard_period_open_end_date',key,"closing-period",[row.period_id, actor.companyId, row.end_date]), nativeFinanceGuard('finance_guard_earlier_periods_closed',key,"earlier-periods",[actor.companyId, row.period_id, row.end_date, row.start_date])] : []),
                ...(journal?.steps ?? []),
            ]);
        }
    });
}
