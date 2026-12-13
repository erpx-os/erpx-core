import { withFinancePurchasedCommand, withFinancePurchasedRead, requireFinanceCurrentAuthority } from "@erpx/finance-server/adapters/purchase-boundary";
import { financeDueDrafts, financeDueDraftsWorker } from '@erpx/collaboration-server/public/native/native-finance-due-drafts';
import {holdingPurchaseReadLocks, checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-command-boundary";
import {financePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import { flushFinanceDeferredEffects } from "@erpx/finance-server/adapters/finance-transactions";
import "server-only";
import {nativeFinanceLockEffect} from './native-finance-lock';
import {nativeFinanceGuard,nativeFinanceReadFirst,nativeFinanceReadAll} from './native-finance-read';
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { HoldingId } from "../../../../../platform/runtime/server/src/public/runtime";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";
import { businessBillingSchema, recognitionRunSchema, prepareBusinessBilling, prepareRecognitionRun } from "@erpx/finance-server/public/finance-business-contracts";
import { assetPolicyRunSchema, prepareAssetPolicyRun } from "@erpx/finance-server/public/finance-asset-policies";
import { instrumentRunSchema, prepareInstrumentRun } from "@erpx/finance-server/public/finance-instruments";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { createFinanceDueDrafts } from "@erpx/finance-server/application/due-drafts";
import { financeDueDraftSchema, financeDueDecisionSchema, type Kind, type Row } from "@erpx/finance-server/domain/due-drafts";
import { financeDelegatedAssignment, financeDueAssignment, financeDueAuthority } from "@erpx/identity-access-server/public/finance-delegation";
export { financeDueDraftSchema, financeDueDecisionSchema } from "@erpx/finance-server/domain/due-drafts";
const sources: Record<Kind, string> = { billing: "finance_business_contracts", recognition: "finance_business_billing_runs", asset_depreciation: "finance_asset_policy_editions", instrument_payment: "finance_instrument_editions" };
const sourceKinds: Record<Kind, string> = { billing: 'finance_rd_due_source_billing', recognition: 'finance_rd_due_source_recognition', asset_depreciation: 'finance_rd_due_source_asset', instrument_payment: 'finance_rd_due_source_instrument' };
export async function financeDueWorkspace(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>nativeDue(db).financeDueWorkspace(actor)); }
export async function scheduleFinanceDraft(actor: WorkContext, raw: z.input<typeof financeDueDraftSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.due-draft.schedule",purpose:"settle-existing",capability:raw.kind==="instrument_payment"?"finance.advanced":"finance.accounting"},tx=>nativeDue(tx,true).scheduleFinanceDraft(actor,raw,key)); }
export async function decideFinanceDueDraft(actor: WorkContext, id: string, raw: z.input<typeof financeDueDecisionSchema>, action: "retry" | "cancel", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.due-draft.${action}`,purpose:action==="cancel"?"history":"settle-existing",capability:"finance.accounting",companyPurchases:async db=>{const row=await nativeFinanceReadFirst<{kind:string}>('finance_rd_due_draft_kind',[id,actor.companyId],db);return row?.kind==="instrument_payment"?[{companyId:actor.companyId,capability:"finance.advanced",purpose:action==="cancel"?"history" as const:"settle-existing" as const}]:[];}},tx=>nativeDue(tx,true).decideFinanceDueDraft(actor,id,raw,action,key)); }
export async function drainFinanceDueDrafts(write: SqlDatabase, holdingId: HoldingId, now = new Date()): Promise<number> { return nativeDue(write).drainFinanceDueDrafts(holdingId, now); }
function nativeDue(provided?: SqlDatabase, providedOwned=false) {
    let pending: Promise<SqlDatabase> | undefined, owned: SqlDatabase | undefined;
    const database = () => owned ? Promise.resolve(owned) : provided ? Promise.resolve(provided) : pending!;
    let completions: {actor:WorkContext;capability:string;purpose:"history"|"settle-existing"}[]=[];
    const prepareDue = async <Result>(actor:WorkContext,key:string,operation:string,capability:string,run:(database:SqlDatabase)=>Promise<Result>) => {
      const db=await database();
      if(await financePackageEnforcementMode()!=="disabled"){
        const prior=await nativeFinanceReadFirst('finance_rd_command_receipt_exists',[key,operation,actor.userId,actor.companyId],db);
        completions.push({actor,capability,purpose:prior?"history":"settle-existing"});
      }
      return withFinancePurchasedCommand(actor,{key,operation,purpose:"settle-existing",capability},tx=>run(tx??db),db);
    };
    return createFinanceDueDrafts({ error: (...args) => new ApiError(...args), businessError: error => error instanceof ApiError ? { code: error.code, message: error.message } : null, permission: requirePermission, now: Date.now, hash: sha256, ready: async (actor) => { if (!provided)
            await (pending ??= holdingResources(actor.holdingId).then(r => r.write)); }, transaction: async <Result>(work: () => Promise<Result>) => providedOwned ? work() : financeTransaction(await database(), async (tx) => { owned = tx;completions=[]; try {
            if(await financePackageEnforcementMode()!=="disabled")await tx.batch(holdingPurchaseReadLocks(tx));
            const result=await work();
            if(completions.length){await flushFinanceDeferredEffects(tx);for(const completion of completions){await requireFinanceCurrentAuthority(tx,completion.actor,`finance-due-final:${crypto.randomUUID()}`);await checkPurchasedCapability(tx,await financePackageEnforcementMode(),{companyId:completion.actor.companyId,capability:completion.capability,purpose:completion.purpose});}}
            return result;
        }
        finally {
            owned = undefined;completions=[];
        } }), replay: async (actor, key, op, id, input) => replayCommand(await database(), actor, key, op, id, input), workspace: async (actor) => (await nativeFinanceReadAll<Row>(await financePackageEnforcementMode()==='enforced'?'finance_rd_due_workspace_scoped':'finance_rd_due_workspace_open',[actor.companyId],await database())).results, source: async (actor, input) => nativeFinanceReadFirst<Row>(sourceKinds[input.kind],[input.sourceId, actor.companyId],await database()), assignment: async (actor, now) => financeDelegatedAssignment(await database(), actor, now), dueAssignment: async (row, now) => financeDueAssignment(await database(), row, now), authority: async (row) => financeDueAuthority(await database(), row),
        commitSchedule: async ({ actor, input, id, op, key, sourceVersion, assignmentVersion, bytes, hash, now }) => { const db = await database(); // The native due-draft owner write carries receipt/audit/outbox in this unit.
        await db.batch([await financeDueDrafts(db, actor.companyId).schedule({ id, companyId: actor.companyId, holdingId: actor.holdingId, kind: input.kind, sourceId: input.sourceId, runOn: input.runOn, sourceVersion, inputJson: bytes, inputHash: hash, userId: actor.userId, assignmentId: actor.assignmentId, assignmentVersion, role: actor.role, reason: input.reason, now })]); return { id, status: "scheduled", version: 1 }; }, row: async (actor, id) => nativeFinanceReadFirst<Row>('finance_rd_due_draft_row', [id, actor.companyId], await database()), commitDecision: async ({ actor, id, input, op, key, status, now }) => { const db = await database(); await db.batch([nativeFinanceGuard('finance_guard_due_draft_schedule_version', key, "schedule-version", [id, actor.companyId, input.expectedVersion]), await financeDueDrafts(db, actor.companyId).decide({ status, now, id })]); return { id, status, version: input.expectedVersion + 1 }; },
        candidates: async (holdingId, today, time) => (await nativeFinanceReadAll<{id:string}>(await financePackageEnforcementMode()==='enforced'?'finance_rd_due_candidates_scoped':'finance_rd_due_candidates_open',[holdingId,today,time],await database())).results, claim: async (id, time) => nativeFinanceLockEffect('finance_lock_due_drafts_rowu_skip', [id,time], await database()).first<Row>(), prepareBilling: async (actor, id, input, key) => prepareDue(actor,key,"finance.business-billing.prepare","finance.accounting",db=>prepareBusinessBilling(actor, id, input as z.input<typeof businessBillingSchema>, key, db)), prepareRecognition: async (actor, input, key) => prepareDue(actor,key,"finance.recognition.prepare","finance.accounting",db=>prepareRecognitionRun(actor, input as z.input<typeof recognitionRunSchema>, key, db)), prepareAsset: async (actor, id, input, key) => prepareDue(actor,key,"finance.asset-policy-run.prepare","finance.accounting",db=>prepareAssetPolicyRun(actor, id, input as z.input<typeof assetPolicyRunSchema>, key, db)), prepareInstrument: async (actor, id, input, key) => prepareDue(actor,key,"finance.instrument-run.prepare","finance.advanced",db=>prepareInstrumentRun(actor, id, input as z.input<typeof instrumentRunSchema>, key, db)), complete: async (row, result, time, holdingId) => { await financeDueDraftsWorker(await database(), holdingId).complete({ result, time, id: row.id }); }, block: async (id, code, message, time, holdingId) => { await financeDueDraftsWorker(await database(), holdingId).block({ code, message, time, id }); } });
}
