import { withFinancePurchasedRead, withFinanceConfigurationCommand } from "@erpx/finance-server/adapters/purchase-boundary";
import { financeOwnerDecisionEffects } from "@erpx/workflow-server/public/finance-owner-decision-effects";
import { createAccountingProfiles } from '@erpx/finance-server/application/accounting-profiles';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { createHash } from "node:crypto";
import { z } from "zod";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { nativeFinanceReadAll, nativeFinanceReadFirst, nativeFinanceGuard } from './native-finance-read';
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
export { accountingProfileSchema, accountingProfileDecisionSchema, type AccountingProfile } from '@erpx/finance-server/domain/accounting-profiles';
import { accountingProfileSchema, accountingProfileDecisionSchema, type AccountingProfile } from '@erpx/finance-server/domain/accounting-profiles';
export async function accountingProfiles(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>profileService(db).accountingProfiles(actor),"finance.accounting",true); }
export async function prepareAccountingProfile(actor: WorkContext, input: z.input<typeof accountingProfileSchema>, key: string) { return withFinanceConfigurationCommand(actor,{key,operation:"finance.profile.prepare",purpose:"new-work"},tx=>profileService(tx).prepareAccountingProfile(actor,input,key)); }
export async function decideAccountingProfile(actor: WorkContext, id: string, decision: "approve" | "reject", input: z.input<typeof accountingProfileDecisionSchema>, key: string) { return withFinanceConfigurationCommand(actor,{key,operation:`finance.profile.${decision}`,purpose:"settle-existing"},tx=>profileService(tx).decideAccountingProfile(actor,id,decision,input,key)); }
export async function financialEvents(actor: WorkContext, query: {
    chartId: string;
    startDate?: string;
    endDate?: string;
}) { return withFinancePurchasedRead(actor,db=>profileService(db).financialEvents(actor,query)); }
function profileService(provided?: SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined = provided ? Promise.resolve(provided) : undefined;
    const db = (actor: WorkContext) => pending ??= holdingResources(actor.holdingId).then(r => r.write);
    return createAccountingProfiles({ error: (...args) => new ApiError(...args), authorize: requirePermission, ready: async (actor) => { await db(actor); }, now: Date.now, replay: async <Result>(actor:WorkContext,key:string,operation:string,id:string,input:unknown) => replayCommand<Result>(await db(actor), actor, key, operation, id, input), profiles: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<AccountingProfile>('finance_rd_profile_list', [actor.companyId], write)).results; }, activeChart: async (facts) => {
            const { input, actor } = facts;
            const write = await db(actor);
            return nativeFinanceReadFirst<{
                base_currency: string;
            }>('finance_rd_accounting_profile_active_chart',[input.statutoryChartId,actor.companyId],write);
        }, approvedExists: async (facts) => { const { actor } = facts; const write = await db(actor); return !!await nativeFinanceReadFirst<Record<string, unknown>>('finance_rd_profile_approved_exists', [actor.companyId], write); }, commitPrepareProfile: async (facts) => {
            const { actor, key, input, id } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, "finance.profile.prepare", input, id, 1, { id, status: "draft", version: 1 }, 'collab_finance_accounting_profile_create', [
                id, actor.companyId, input.statutoryChartId, input.standard, input.fiscalStartMonth, input.effectiveDate,
                input.eligibilityEvidence, input.policyEvidence, input.taxBasis, input.inventoryPolicy,
                input.depreciationPolicy, actor.userId, Date.now(),
            ], [
                nativeFinanceGuard('finance_guard_accounting_profile_active_thb_chart', key, "ledger", [input.statutoryChartId, actor.companyId]),
                nativeFinanceGuard('finance_guard_accounting_profile_no_approved', key, "profile", [actor.companyId]),
            ]);
        }, profile: async (facts) => { const { id, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<AccountingProfile>('finance_rd_accounting_profile_row',[id,actor.companyId],write); }, commitProfileDecision: async (facts) => {
            const { actor, key, operation, input, id, status, decision, profile, now } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, operation, input, id, input.expectedVersion + 1, { id, status, version: input.expectedVersion + 1 }, 'collab_finance_accounting_profile_decide', [
                status, actor.userId, input.reason, now, id, actor.companyId,
            ], [
                nativeFinanceGuard('finance_guard_accounting_profile_draft_version', key, "profile", [id, actor.companyId, input.expectedVersion]),
                ...(decision === "approve" ? [
                    nativeFinanceGuard('finance_guard_accounting_profile_active_thb_chart', key, "ledger", [profile.statutory_chart_id, actor.companyId]),
                    nativeFinanceGuard('finance_guard_accounting_profile_no_approved', key, "single-statutory-ledger", [actor.companyId]),
                ] : []),
                financeOwnerDecisionEffects(write).appendRetainedLayoutDecision({id:crypto.randomUUID(),commandId:key,recordId:id,action:operation,actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:input.expectedVersion,inputDigest:createHash("sha256").update(JSON.stringify(input)).digest("hex"),createdAt:now}),
            ]);
        }, chartExists: async (facts) => { const { query, actor } = facts; const write = await db(actor); return !!await nativeFinanceReadFirst('finance_rd_accounting_profile_chart_exists',[query.chartId,actor.companyId],write); }, events: async (facts) => {
            const { actor, query } = facts;
            const write = await db(actor);
            return (await nativeFinanceReadAll<AccountingProfile>('finance_rd_profile_events', [actor.companyId, query.chartId, query.startDate ?? null, query.startDate ?? null, query.endDate ?? null, query.endDate ?? null], write)).results;
        } });
}
