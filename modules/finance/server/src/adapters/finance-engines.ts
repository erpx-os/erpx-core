import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceEngines } from '@erpx/collaboration-server/public/native/native-finance-engines';
import {nativePeriodCloseReadiness} from '@erpx/finance-server/adapters/finance-workspace';
import { createFinanceEngines } from '@erpx/finance-server/application/engines';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import "server-only";
import { nativeFinanceGuard, nativeFinanceReadAll, nativeFinanceReadFirst, nativeFinanceReadScalarFirst } from './native-finance-read';
import { z } from "zod";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommandCommit,nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
type Row = Record<string, string | number | null>;
export { calculationRunSchema, calculationDecisionSchema } from '@erpx/finance-server/domain/engines';
import { calculationRunSchema, calculationDecisionSchema } from '@erpx/finance-server/domain/engines';
async function digest(value: unknown) { return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(JSON.stringify(value))))).map(byte => byte.toString(16).padStart(2, "0")).join(""); }
export async function financeEngineWorkspace(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>engineService(db).financeEngineWorkspace(actor),"finance.advanced"); }
export async function createCalculationRun(actor: WorkContext, raw: z.input<typeof calculationRunSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.calculation.prepare",purpose:"new-work",capability:"finance.advanced"},tx=>engineService(tx).createCalculationRun(actor,raw,key)); }
export async function decideCalculationRun(actor: WorkContext, runId: string, input: z.infer<typeof calculationDecisionSchema>, action: "review" | "approve" | "reject", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.calculation.${action}`,purpose:"settle-existing",capability:"finance.advanced"},tx=>engineService(tx).decideCalculationRun(actor,runId,input,action,key)); }
export async function calculationRunDetail(actor: WorkContext, runId: string) { return withFinancePurchasedRead(actor,db=>engineService(db).calculationRunDetail(actor,runId),"finance.advanced"); }
export async function snapshotCloseChecks(actor: WorkContext, periodId: string, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.close.check",purpose:"settle-existing",capability:"finance.close"},tx=>engineService(tx).snapshotCloseChecks(actor,periodId,key)); }
function engineService(provided?: SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined = provided ? Promise.resolve(provided) : undefined;
    const db = (actor: WorkContext) => pending ??= holdingResources(actor.holdingId).then(r => r.write);
    return createFinanceEngines({ error: (...args) => new ApiError(...args), authorize: requirePermission, now: Date.now, ready: async (actor) => { await db(actor); }, digest, replay: async (actor, key, operation, id, input) => replayCommand(await db(actor), actor, key, operation, id, input), closeCounts: async (actor, period, periodId) => {
            const write = await db(actor);
            const checks = [
                { key: "draft-journals", kind: "finance_rd_engine_close_draft_journals", args: [actor.companyId, periodId] },
                { key: "draft-invoices", kind: "finance_rd_engine_close_draft_invoices", args: [actor.companyId, period.start_date, period.end_date] },
                { key: "unmatched-bank", kind: "finance_rd_engine_close_unmatched_bank", args: [actor.companyId, period.start_date, period.end_date] },
                { key: "open-manufacturing" },
                { key: "unapproved-calculations", kind: "finance_rd_engine_close_unapproved_calculations", args: [actor.companyId, periodId] },
            ];
            const values = [] as Array<{
                key: string;
                count: number;
                status: "pass" | "block";
            }>;
            for (const check of checks) {
                // open-manufacturing is owned by the native period-close readiness
                // computation; no manufacturing-order SQL is authored here.
                const count = check.key === "open-manufacturing"
                    ? (await nativePeriodCloseReadiness(actor, periodId)).openManufacturing
                    : Number(await nativeFinanceReadScalarFirst<string | number>(check.kind!, check.args!, write, "n") ?? 0);
                values.push({ key: check.key, count, status: count ? "block" : "pass" });
            }
            return values.map(({ key, count }) => ({ key, count }));
        }, runs: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<Row>('finance_rd_engine_run_list',[actor.companyId],write)).results; },
        counts: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<Row>('finance_rd_engine_run_counts',[actor.companyId],write)).results; },
        periods: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<Row>('finance_rd_engine_period_list',[actor.companyId],write)).results; },
        periodExists: async (facts) => { const { parsed, actor } = facts; const write = await db(actor); return !!await nativeFinanceReadFirst('finance_rd_engine_period_exists',[parsed.periodId, actor.companyId],write); },
        policyApproved: async (facts) => { const { parsed, actor } = facts; const write = await db(actor); return !!await nativeFinanceReadFirst('finance_rd_engine_policy_approved',[parsed.policyId,actor.companyId,parsed.policyVersion],write); },
        commitPreparedCalculation: async (facts) => {
            const { actor, key, parsed, runId, output, sourceHash, result, explanation, now } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, "finance.calculation.prepare", parsed, runId, 1, output, 'collab_calc_run_prepare', [runId, actor.companyId, actor.holdingId, parsed.kind, parsed.policyId ?? null, parsed.policyVersion, parsed.periodId ?? null, parsed.currency, parsed.currencyScale, sourceHash, JSON.stringify(parsed.input), JSON.stringify(result), JSON.stringify(explanation), actor.userId, now, now, crypto.randomUUID(), runId, actor.userId, await digest(result), now]);
        },
        run: async (facts) => { const { runId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<Row>('finance_rd_engine_calculation_run',[runId, actor.companyId],write); },
        commitCalculationDecision: async (facts) => {
            const { actor, key, operation, input, runId, version, output, run, action, next, now } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, operation, input, runId, version, output, action === "review" ? 'collab_calc_run_review' : 'collab_calc_run_approve', [next, now, actor.userId, runId, crypto.randomUUID(), runId, version, action, actor.userId, input.reason, await digest(JSON.parse(String(run.result_json))), now], [
                nativeFinanceGuard('finance_guard_engine_run_version', key, "run-version", [runId, actor.companyId, run.status, run.version]),
            ]);
        },
        runDetail: async (facts) => { const { runId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<Row>('finance_rd_engine_calculation_run',[runId, actor.companyId],write); },
        events: async (facts) => { const { runId, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<Row>('finance_rd_engine_run_events',[runId],write)).results; },
        period: async (facts) => { const { periodId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<Row>('finance_rd_engine_period',[periodId, actor.companyId],write); },
        commitCloseSnapshot: async (facts) => { const { actor, key, periodId, period, output, values, sourceVersion, now } = facts; const write = await db(actor); return nativeFinanceCommandCommit(write, actor, key, "finance.close.check", { periodId }, periodId, Number(period.close_version), output, await Promise.all(values.map(async check => await nativeFinanceEngines(write, actor.companyId).closeCheck([crypto.randomUUID(), actor.companyId, periodId, check.key, sourceVersion, check.status, check.count, JSON.stringify(check), now, actor.userId])))); } });
}
