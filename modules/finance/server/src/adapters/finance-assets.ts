import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceAssets } from '@erpx/collaboration-server/public/native/native-finance-assets';
import {nativeFinanceGuard,nativeFinanceLockEffect,nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceReadScalarFirst} from './native-finance-read';
import { financeOwnerDecisionEffects } from "@erpx/workflow-server/public/finance-owner-decision-effects";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import {snapshotMoney} from '@erpx/finance-server/public/company-money';
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { createAssets } from "@erpx/finance-server/application/assets";
import { assetSchema, assetEditSchema, assetActivationSchema, assetDepreciationSchema, assetDecisionSchema, assetDisposalSchema, type Asset, type AssetRow, type Disposal } from "@erpx/finance-server/domain/assets";
export { assetSchema, assetEditSchema, assetActivationSchema, assetDepreciationSchema, assetDecisionSchema, assetDisposalSchema } from "@erpx/finance-server/domain/assets";
function assetGuards(write: SqlDatabase, actor: WorkContext, id: string, asset: Asset) {
    return [
        nativeFinanceLockEffect('finance_lock_assets_rowu', [asset.id,actor.companyId], write),
        nativeFinanceGuard('finance_guard_asset_version', id, "asset-version", [asset.id, actor.companyId, asset.version, asset.status]),
    ];
}
async function event(write: SqlDatabase, actor: WorkContext, key: string, assetId: string, assetVersion: number, type: string, payload: unknown, createdAt: number) {
    return await nativeFinanceAssets(write, actor.companyId).eventInsert([`asset-event-${key}`, assetId, actor.companyId, type, assetVersion, key, JSON.stringify(payload), actor.userId, createdAt]);
}
export async function assetDetail(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>nativeAssets(db).assetDetail(actor, id),"finance.accounting",false,["finance.asset-recognition","finance.asset-disposal"]); }
export async function assetPage(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>nativeAssets(db).assetPage(actor),"finance.accounting",false,["finance.asset-recognition","finance.asset-disposal"]); }
export async function assetOptions(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>nativeAssets(db).assetOptions(actor),"finance.accounting",false,["finance.asset-recognition","finance.asset-disposal"]); }
export async function createAsset(actor: WorkContext, input: z.infer<typeof assetSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.asset.create",purpose:"new-work", alternativeCapabilities:["finance.asset-recognition"]},tx=>nativeAssets(tx,Boolean(tx)).createAsset(actor, input, key)); }
export async function editAsset(actor: WorkContext, id: string, input: z.infer<typeof assetEditSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.asset.edit",purpose:"new-work", alternativeCapabilities:["finance.asset-recognition"]},tx=>nativeAssets(tx,Boolean(tx)).editAsset(actor, id, input, key)); }
export async function cancelDraftAsset(actor: WorkContext, id: string, input: z.infer<typeof assetDecisionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.asset.cancel",purpose:"settle-existing", alternativeCapabilities:["finance.asset-recognition"]},tx=>nativeAssets(tx,Boolean(tx)).cancelDraftAsset(actor, id, input, key)); }
export async function activateAsset(actor: WorkContext, id: string, input: z.infer<typeof assetActivationSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.asset.activate",purpose:"settle-existing", alternativeCapabilities:["finance.asset-recognition"]},tx=>nativeAssets(tx,Boolean(tx)).activateAsset(actor, id, input, key)); }
export async function depreciateAsset(actor: WorkContext, id: string, input: z.infer<typeof assetDepreciationSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.asset.depreciate",purpose:"settle-existing"},tx=>nativeAssets(tx,Boolean(tx)).depreciateAsset(actor, id, input, key)); }
export async function prepareAssetDisposal(actor: WorkContext, id: string, input: z.infer<typeof assetDisposalSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.asset.disposal.prepare",purpose:"settle-existing", alternativeCapabilities:["finance.asset-disposal"]},tx=>nativeAssets(tx,Boolean(tx)).prepareAssetDisposal(actor, id, input, key)); }
export async function decideAssetDisposal(actor: WorkContext, id: string, action: "post" | "cancel", input: z.infer<typeof assetDecisionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.asset.disposal.${action}`,purpose:"settle-existing", alternativeCapabilities:["finance.asset-disposal"]},tx=>nativeAssets(tx,Boolean(tx)).decideAssetDisposal(actor, id, action, input, key)); }
function nativeAssets(provided?:SqlDatabase, providedOwned=false) {
    let pending: Promise<SqlDatabase> | undefined, owned: SqlDatabase | undefined;
    const database = (actor: WorkContext) => owned ? Promise.resolve(owned) : provided ? Promise.resolve(provided) : pending ??= holdingResources(actor.holdingId).then(r => r.write);
    const journals = new Map<string, Awaited<ReturnType<typeof prepareJournal>>>(), policies = new Map<string, Awaited<ReturnType<typeof import("@erpx/finance-server/public/finance-asset-policies")["prepareAssetPolicyDisposal"]>>>();
    let decisionSteps: SqlStatement[] = [];
    return createAssets({ error: (...args) => new ApiError(...args), permission: requirePermission, now: Date.now, id: () => crypto.randomUUID(), hash: sha256, ready: async (actor) => { await database(actor); }, transaction: async <Result>(actor: WorkContext, work: () => Promise<Result>) => providedOwned ? work() : financeTransaction(await database(actor), async (tx) => { owned = tx; try {
            return await work();
        }
        finally {
            owned = undefined;
        } }), replay: async (actor, key, op, id, input) => replayCommand(await database(actor), actor, key, op, id, input),
        asset: async (actor, id) => nativeFinanceReadFirst<Asset>('finance_rd_asset_row',[id, actor.companyId],await database(actor)),
        accountRows: async (actor, ids) => (await nativeFinanceReadAll<{ id: string; chart_id: string; category: string }>('finance_rd_asset_account_rows', [actor.companyId, ids.cost, ids.accumulated ?? null, ids.expense ?? null], await database(actor))).results,
        secondaryChart: async (actor, chart) => !!await nativeFinanceReadFirst('finance_rd_secondary_chart_rule_approved',[actor.companyId,chart],await database(actor)),
        events: async (actor, id) => (await nativeFinanceReadAll<AssetRow>('finance_rd_asset_event_list', [id], await database(actor))).results,
        depreciations: async (actor, id) => (await nativeFinanceReadAll<AssetRow>('finance_rd_asset_depreciations',[id],await database(actor))).results,
        disposals: async (actor, id) => (await nativeFinanceReadAll<AssetRow>('finance_rd_asset_disposal_list', [id], await database(actor))).results,
        page: async (actor) => (await nativeFinanceReadAll<AssetRow>('finance_rd_asset_reference_list',[actor.companyId],await database(actor))).results,
        options: async (actor) => { const write = await database(actor), [accounts, periods, dimensions, dimensionValues] = await Promise.all([nativeFinanceReadAll('finance_rd_asset_options_accounts', [actor.companyId], write), nativeFinanceReadAll('finance_rd_asset_period_options',[actor.companyId],write), nativeFinanceReadAll('finance_rd_asset_dimension_options',[actor.companyId],write), nativeFinanceReadAll('finance_rd_asset_dimension_values', [actor.companyId], write)]); return { accounts: accounts.results as AssetRow[], periods: periods.results as AssetRow[], dimensions: dimensions.results as AssetRow[], dimensionValues: dimensionValues.results as AssetRow[] }; },
        reviewedPolicy: async (actor, id) => !!await nativeFinanceReadFirst('finance_rd_asset_reviewed_policy', [id], await database(actor)),
        pendingDisposal: async (actor, id) => !!await nativeFinanceReadFirst('finance_rd_asset_draft_disposal',[id],await database(actor)),
        depreciationHistory: async (actor, id) => (await nativeFinanceReadAll<{ ordinal: number; amount_minor: number }>('finance_rd_asset_depreciation_history', [id], await database(actor))).results,
        latestDepreciation: async (actor, id) => await nativeFinanceReadScalarFirst<string | null>('finance_rd_asset_latest_depreciation', [id], await database(actor), 'date') ?? null,
        disposalAccounts: async (actor, chart, input) => (await nativeFinanceReadAll<{
            id: string;
            category: string;
        }>('finance_rd_asset_disposal_accounts', [actor.companyId, chart, input.proceedsAccountId ?? null, input.gainAccountId, input.lossAccountId], await database(actor))).results,
        disposal: async (actor, id) => nativeFinanceReadFirst<Disposal>('finance_rd_asset_disposal_row',[id, actor.companyId],await database(actor)),
        retainedPolicyHash: async (actor, id) => await nativeFinanceReadScalarFirst<string | null>('finance_rd_asset_retained_policy_hash', [id], await database(actor), 'policy_source_hash') ?? null,
        preparePolicyDisposal: async (actor, assetId, input, key, status) => { const plan = await (await import("@erpx/finance-server/public/finance-asset-policies")).prepareAssetPolicyDisposal(await database(actor), actor, assetId, input, key, status); policies.set(input.id, plan); return { hash: plan.hash, dimensions: plan.dimensions, journalIds: plan.journalIds }; },
        prepareJournal: async (actor, input, key) => { const plan = await prepareJournal(await database(actor), actor, input, key, "posted"); journals.set(plan.result.id, plan); return { result: { id: plan.result.id } }; },
        prepareMoney: async (actor, input) => { await snapshotMoney(await database(actor), actor, input); },
        prepareDecision: async (actor, id, key, asset, disposal) => { const write = await database(actor); decisionSteps = [...assetGuards(write, actor, key, asset), nativeFinanceLockEffect('finance_lock_asset_disposals_rowu', [id], write), nativeFinanceGuard('finance_guard_asset_disposal_draft', key, "disposal-version", [id, actor.companyId, disposal.version])]; },
        commitCreate: async ({ actor, input, key, id, amount, now, result }) => {
            const write = await database(actor);
            return nativeFinanceCommit(write, actor, key, "finance.asset.create", input, id, 1, result, 'collab_asset_create', [id, actor.companyId, input.assetNumber, input.name, input.accountId, input.depreciationAccountId ?? null, input.depreciationExpenseAccountId ?? null, input.currency, amount.cost, amount.residual, input.usefulLifeMonths, input.inServiceDate, actor.userId, now, now, `asset-event-${key}`, id, actor.companyId, "created", 1, key, JSON.stringify(input), actor.userId, now]);
        },
        commitEdit: async ({ actor, input, key, id, asset, amount, next, now, result }) => {
            const write = await database(actor);
            return nativeFinanceCommit(write, actor, key, "finance.asset.edit", input, id, next, result, 'collab_asset_edit', [input.assetNumber, input.name, input.accountId, input.depreciationAccountId ?? null, input.depreciationExpenseAccountId ?? null, input.currency, amount.cost, amount.residual, input.usefulLifeMonths, input.inServiceDate, next, now, id, `asset-event-${key}`, id, actor.companyId, "edited", next, key, JSON.stringify(input), actor.userId, now], assetGuards(write, actor, key, asset));
        },
        commitCancel: async ({ actor, input, key, id, asset, now, result }) => {
            const write = await database(actor);
            return nativeFinanceCommit(write, actor, key, "finance.asset.cancel", input, id, result.version, result, 'collab_asset_cancel', [result.version, now, id, `asset-event-${key}`, id, actor.companyId, "cancelled", result.version, key, JSON.stringify(input), actor.userId, now], assetGuards(write, actor, key, asset));
        },
        commitActivate: async ({ actor, input, key, id, asset, next, now, result, journalId, decisionId, decisionHash }) => {
            const write = await database(actor);
            const journal = journals.get(journalId)!;
            return nativeFinanceCommit(write, actor, key, "finance.asset.activate", input, id, next, result, 'collab_asset_activate', [journal.result.id, actor.userId, next, now, id, `asset-event-${key}`, id, actor.companyId, "activated", next, key, JSON.stringify({ ...input, journalId: journal.result.id }), actor.userId, now], [...assetGuards(write, actor, key, asset), ...journal.steps, financeOwnerDecisionEffects(write).appendReviewedDecision({id:decisionId,commandId:key,recordId:id,action:"activate",actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:asset.version,inputDigest:decisionHash,createdAt:now})]);
        },
        commitDepreciation: async ({ actor, input, key, id, asset, next, index, amount, target, now, result, journalId }) => {
            const write = await database(actor);
            const journal = journals.get(journalId)!;
            return nativeFinanceCommit(write, actor, key, "finance.asset.depreciate", input, id, next, result, 'collab_asset_depreciate', [`asset-depreciation-${key}`, id, actor.companyId, input.entryDate.slice(0, 7), index + 1, input.periodId, input.entryDate, amount, journal.result.id, next, key, now, Number(target), next, now, id, `asset-event-${key}`, id, actor.companyId, "depreciated", next, key, JSON.stringify({ ...input, amountMinor: amount, journalId: journal.result.id }), actor.userId, now], [...assetGuards(write, actor, key, asset), nativeFinanceGuard('finance_guard_asset_policy_absent', key, "asset-policy-owner", [id]), nativeFinanceGuard('finance_guard_asset_draft_disposal_absent', key, "asset-disposal", [id]), ...journal.steps]);
        },
        commitPrepareDisposal: async ({ actor, input, key, id, asset, disposalId, amount, now, result, policy }) => {
            const write = await database(actor);
            return nativeFinanceCommit(write, actor, key, "finance.asset.disposal.prepare", input, disposalId, 1, result, 'collab_asset_disposal_prepare', [disposalId, id, actor.companyId, asset.version, input.periodId, input.entryDate, amount, input.proceedsAccountId ?? null, input.gainAccountId, input.lossAccountId, input.evidenceRef, actor.userId, now, now, policy.hash, `asset-event-${key}`, id, actor.companyId, "disposal_prepared", asset.version, key, JSON.stringify({ ...input, disposalId }), actor.userId, now], assetGuards(write, actor, key, asset));
        },
        commitDisposal: async ({ actor, id, action, input, key, operation, disposal, asset, journalId, secondaryJournalIds, now, result, decisionId, decisionHash }) => {
            const write = await database(actor);
            const effects = [...decisionSteps];
            if (action === "post") {
                const journal = journals.get(journalId!)!, policy = policies.get(id)!;
                effects.push(...journal.steps, ...policy.steps);
            }
            effects.push(financeOwnerDecisionEffects(write).appendReviewedDecision({id:decisionId,commandId:key,recordId:id,action:action,actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:disposal.version,inputDigest:decisionHash,createdAt:now}));
            return nativeFinanceCommit(write, actor, key, operation, input, id, result.version, result, 'collab_asset_disposal_decide', [now, asset.id, result.status, journalId, actor.userId, result.version, now, id, `asset-event-${key}`, asset.id, actor.companyId, action === "post" ? "disposed" : "disposal_cancelled", result.assetVersion, key, JSON.stringify({ ...input, disposalId: id, journalId, secondaryJournalIds }), actor.userId, now], effects);
        }
    });
}
