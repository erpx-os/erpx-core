import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import { clearWorkflowCommandAssertions } from "@erpx/workflow-server/public/command-assertion-effects";
import { nativeFinanceOwnerWriteSystem } from './native-finance-owner-write';
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import {aiRequestQuotaLock} from "@erpx/agent-server/public/ai-quota";
import "server-only";
import {nativeFinanceLockEffect} from './native-finance-lock';
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { financeAiDate } from "@erpx/finance-ui/lib/finance-ai";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { BetaEnvironment } from "@erpx/manage-erpx-server/public/beta-config";
import { isTransactionalSqlDatabase, type SqlDatabase, type SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommandCommit,nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { captureJobAuthority, requireJobAuthority } from "@erpx/identity-access-server/public/iam-jobs";
import { iamMutationGuards } from "@erpx/identity-access-server/public/iam-store";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { resolveAiProvider, aiSnapshotGuard, aiUsageStatement } from "@erpx/agent-server/public/ai-providers";
import { generateProviderJson, withAiGatewayScope } from "@erpx/agent-server/public/ai-transport";
import { assertProductionModuleEnabled, productionFeatureGuard } from "@erpx/pms-server/public/feature-availability";
import { financeAiRevision, financeAiSnapshot, requireFinanceAiScope } from "@erpx/finance-server/public/finance-ai-source";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";

import {createFinanceAi,type FinanceAiDraftInput,type FinanceAiDraftPlan} from '@erpx/finance-server/application/ai';
import {systemPrompt,type FinanceAiPolicy,type FinanceAiProposal} from '@erpx/finance-server/domain/ai';
import {financeAiReceiptCandidates} from '@erpx/people-payroll-server/public/finance-ai-receipt-candidates';
export type {FinanceAiPolicy,FinanceAiProposal} from '@erpx/finance-server/domain/ai';
const event = async (db: SqlDatabase, actor: WorkContext, proposalId: string | null, action: string, evidence: unknown, commandId: string | null) => await nativeFinanceOwnerWriteSystem(db, actor.companyId, 'ai_stmt_1', [crypto.randomUUID(), actor.companyId, proposalId, action, actor.userId, commandId, JSON.stringify(evidence), Date.now()]);
function policyGuard(db: SqlDatabase, key: string, policy: FinanceAiPolicy) { return nativeFinanceGuard('finance_guard_ai_policy_enabled', key, "finance-ai-policy", [policy.company_id, policy.version]); }
async function currentAuthority(db: SqlDatabase, actor: WorkContext) {
  requireJobAuthority(actor); requireFinanceAiScope(actor);
  const key = crypto.randomUUID();
  try { await executeWithNativeEffects(db, [...iamMutationGuards(db, actor, key), clearWorkflowCommandAssertions(db, key)], {db,companyId:actor.companyId,key,now:Date.now()}); }
  catch { throw new ApiError(409, "IAM_JOB_STALE", "The authorizing assignment or access policy changed. Review the Company AI policy."); }
}
const financePolicyTimezoneSql="(SELECT timezone FROM finance_ai_policies WHERE company_id=expense_ai_proposals.company_id)";


function nativeFinanceAi(db:SqlDatabase,env:BetaEnvironment,generate=generateProviderJson){const providers=new Map<string,Awaited<ReturnType<typeof resolveAiProvider>>>();return {...createFinanceAi({error:(...args)=>new ApiError(...args),permission:requirePermission,hasPermission,errorFacts:error=>error instanceof ApiError?{code:error.code,message:error.message}:{code:null,message:null},now:Date.now,id:()=>crypto.randomUUID(),businessDate:financeAiDate,hash:sha256,captureActor:actor=>captureJobAuthority(db,actor),currentAuthority:actor=>currentAuthority(db,actor),enabled:actor=>assertProductionModuleEnabled(db,actor.companyId,'finance'),provider:async(actor,kind)=>{const p=await resolveAiProvider(db,actor.companyId,env,kind,actor.holdingSlug);providers.set(JSON.stringify(p.snapshot),p);return p.snapshot;},snapshot:(actor,input,timezone)=>financeAiSnapshot(db,actor,input,timezone),revision:companyId=>financeAiRevision(db,companyId),replay:(actor,key,operation,id,input)=>replayCommand(db,actor,key,operation,id,input),renewal:(id,token)=>{  let renewing:Promise<unknown>|null=null;
  const renewal=setInterval(()=>{if(renewing)return;renewing=nativeFinanceOwnerWriteSystem(db, 'system', 'ai_stmt_2', [Date.now()+120000,id,token]).then(statement=>statement.run()).catch(()=>{}).finally(()=>{renewing=null;});},30000);
return async()=>{clearInterval(renewal);if(renewing)await renewing;};},generate:async(actor,claimed,snapshot,sourceContent,sessionId)=>{const provider=providers.get(JSON.stringify(snapshot))!;return generate({...withAiGatewayScope(provider.endpoint,`${claimed.usage_id}:${claimed.attempts}`,'finance_proposal',null),sessionId},[{role:'system',content:systemPrompt},{role:'user',content:sourceContent}],2500)},applyInvoice:async(actor,input,key,id)=>{const {createInvoice,invoiceSchema}=await import('@erpx/finance-server/public/finance');return createInvoice(actor,invoiceSchema.parse(input),key,id)},scanExpenses:actor=>financeAiReceiptCandidates(db,actor.companyId),expenseSource:async(actor,id)=>{const {expenseAiSource,expenseAiAllowed}=await import('@erpx/people-payroll-server/public/expense-ai-source');const s=await expenseAiSource(db,actor.companyId,id,null);return {evidenceCount:s.evidence.length,sourceVersion:s.sourceVersion,allowed:s.evidence.length?await expenseAiAllowed(db,actor,s.claim,null):false}},queueExpense:async(actor,id,sourceVersion,policyVersion,key)=>{const {queueExpenseAi}=await import('@erpx/people-payroll-server/public/expense-ai');return queueExpenseAi(db,actor,env,id,{paymentId:null,expectedVersion:sourceVersion,retry:false,financePolicyVersion:policyVersion},key)},policy:async(actor)=>nativeFinanceReadFirst<FinanceAiPolicy>('finance_rd_ai_policy', [actor.companyId], db),
existing:async(actor,input,snapshot,provider,policy)=>nativeFinanceReadFirst<FinanceAiProposal>('finance_rd_ai_proposal_exact', [actor.companyId, input.kind, input.sourceId, snapshot.hash, JSON.stringify(provider), policy.version], db),
quota:async(actor,month,businessDate)=>nativeFinanceReadFirst<{ used: number; allowance: number; daily: number; monthly: number }>('finance_rd_ai_quota',[actor.companyId, month, actor.companyId, actor.companyId, businessDate, actor.companyId, month],db),
claim:async(id,token,now)=>(await nativeFinanceOwnerWriteSystem(db, 'system', 'ai_stmt_3', [token, now + 120000, now, id, now])).first<FinanceAiProposal>(),
savePolicy:async(facts)=>{const {actor,key,operation,input,version,delegate,now}=facts;return nativeFinanceCommit(db, actor, key, operation, input, actor.companyId, version, { id: actor.companyId, version, enabled: input.enabled }, 'collab_ai_policy', [actor.companyId, input.enabled, version, JSON.stringify(input.kinds), input.timezone, input.dailyLimit, input.monthlyLimit, JSON.stringify(delegate), input.reason, actor.userId, now, crypto.randomUUID(), actor.companyId, null, "policy", actor.userId, key, JSON.stringify({ enabled: input.enabled, kinds: input.kinds, version, reason: input.reason, ownerAssignment: actor.assignmentId }), now], [
    ...productionFeatureGuard(db, key, actor.companyId, "finance"),
    nativeFinanceGuard('finance_guard_ai_policy_version', key, "finance-ai-policy-version", [actor.companyId, input.expectedVersion]),
  ]);},
reuseProposal:async(facts)=>{const {actor,key,operation,input,snapshot,old,policy,provider}=facts;return nativeFinanceCommandCommit(db, actor, key, operation, input, input.sourceId, snapshot.version, { id: old.id, state: old.state }, [policyGuard(db, key, policy), aiSnapshotGuard(db, key, provider)]);},
reserve:async(facts)=>{const {actor,key,operation,input,snapshot,old,policy,provider,now,month,businessDate,id,usageId,queuedActor}=facts;
  const usage=[usageId, id, actor.companyId, actor.userId, month, businessDate, now + 15 * 60000, now];
  const event=[crypto.randomUUID(), actor.companyId, id, old ? "retry" : "prepare", actor.userId, key, JSON.stringify({ sourceHash: snapshot.hash, sourceVersion: snapshot.version, policyVersion: policy.version, provider: provider, usageId }), now];
  return nativeFinanceCommit(db, actor, key, operation, input, input.sourceId, snapshot.version, { id, state: "queued" }, old ? 'collab_ai_reserve_retry' : 'collab_ai_reserve_new', old ? [queuedActor, usageId, now, id, ...usage, ...event] : [id, actor.companyId, input.kind, input.sourceId, snapshot.version, snapshot.hash, JSON.stringify(snapshot), JSON.stringify(snapshot.input), snapshot.companyRevision, policy.version, JSON.stringify(provider), queuedActor, usageId, now, now, ...usage, ...event], [
    nativeFinanceLockEffect('finance_lock_ai_policies_rowu', [actor.companyId], db), aiRequestQuotaLock(db,actor.companyId),
    ...productionFeatureGuard(db, key, actor.companyId, "finance"), policyGuard(db, key, policy), aiSnapshotGuard(db, key, provider),
    nativeFinanceGuard('finance_guard_ai_source_revision', key, "finance-ai-source", [actor.companyId, snapshot.companyRevision]),
    nativeFinanceGuard('finance_guard_ai_budget',key,"finance-ai-budget",[actor.companyId, month, actor.companyId, actor.companyId, businessDate, policy.daily_limit, actor.companyId, month, policy.monthly_limit, actor.companyId, now]),
  ]);},
complete:async(facts)=>{const {actor,command,id,token,claimed,result,inputTokens,outputTokens,provider,latest,latestPolicy,current,resultHash}=facts;const run=async(tx:SqlDatabase)=>executeWithNativeEffects(tx, await Promise.all([
      ...iamMutationGuards(tx, actor, command), ...productionFeatureGuard(tx, command, actor.companyId, "finance"), policyGuard(tx, command, latestPolicy), aiSnapshotGuard(tx, command, latest),
      nativeFinanceGuard('finance_guard_ai_source_revision', command, "finance-ai-source", [actor.companyId, current.companyRevision]),
      nativeFinanceGuard('finance_guard_ai_lease', command, "finance-ai-lease", [id, token]),
      await nativeFinanceOwnerWriteSystem(tx, actor.companyId, 'ai_stmt_8', [JSON.stringify(result), Date.now(), id, token]),
      await nativeFinanceOwnerWriteSystem(tx, actor.companyId, 'ai_stmt_9', [inputTokens, outputTokens, claimed.usage_id]),
      aiUsageStatement(tx, `${claimed.usage_id}:${claimed.attempts}`, provider, "finance_proposal", "succeeded", inputTokens, outputTokens),
      await event(tx, actor, id, "ready", { sourceHash: claimed.source_hash, sourceVersion: claimed.source_version, provider: latest, resultHash: resultHash }, null),
      clearWorkflowCommandAssertions(tx, command),
    ]), {db:tx,companyId:actor.companyId,key:command,now:Date.now()});return isTransactionalSqlDatabase(db)?db.transaction(run):run(db);},
failLease:async(id,token,stale,message)=>(await nativeFinanceOwnerWriteSystem(db, 'system', 'ai_stmt_10', [stale ? "stale" : "failed", message, Date.now(), id, token])).first(),
recordFailure:async(facts)=>{const {actor,id,claimed,provider,stale,message,inputTokens,outputTokens}=facts;return db.batch(await Promise.all([
      await nativeFinanceOwnerWriteSystem(db, actor.companyId, 'ai_stmt_11', [inputTokens, outputTokens, claimed.usage_id]),
      ...(provider ? [aiUsageStatement(db, `${claimed.usage_id}:${claimed.attempts}`, provider, "finance_proposal", "failed", inputTokens, outputTokens)] : []),
      await event(db, actor, id, stale ? "stale" : "failed", { message, attempts: claimed.attempts }, null),
    ]));},
pending:async(now)=>(await nativeFinanceReadAll<{ id: string }>('finance_rd_ai_claimable', [now], db)).results,
exhausted:async(now)=>{return db.batch([
    await nativeFinanceOwnerWriteSystem(db, 'system', 'ai_stmt_12', [now, now]),
    await nativeFinanceOwnerWriteSystem(db, 'system', 'ai_stmt_18', [])
  ]);},
proposals:async(actor)=>(await nativeFinanceReadAll<FinanceAiProposal>('finance_rd_ai_proposal_list', [actor.companyId], db)).results,
events:async(actor)=>(await nativeFinanceReadAll<{proposal_id:string;action:string;evidence_json:string;created_at:number}>('finance_rd_ai_events', [actor.companyId], db)).results,
proposal:async(actor,id)=>nativeFinanceReadFirst<FinanceAiProposal>('finance_rd_ai_proposal_point',[id, actor.companyId],db),
dismiss:async(facts)=>{const {actor,key,input,id,row}=facts;return nativeFinanceCommit(db, actor, key, "finance.ai.dismiss", input, id, input.expectedVersion + 1, { id, state: "dismissed", version: input.expectedVersion + 1 }, 'collab_ai_dismiss', [Date.now(), id, crypto.randomUUID(), actor.companyId, id, "dismiss", actor.userId, key, JSON.stringify({ reason: input.reason, sourceHash: row.source_hash }), Date.now()], [
    nativeFinanceGuard('finance_guard_ai_proposal_editable', key, "finance-ai-proposal", [id, actor.companyId, input.expectedVersion]),
  ]);},
draftProposal:async(actor,id,invoiceId)=>nativeFinanceReadFirst<FinanceAiProposal>('finance_rd_ai_proposal_draft',[id, actor.companyId, invoiceId],db),
invoiceProposal:async(actor,id)=>nativeFinanceReadFirst<FinanceAiProposal>('finance_rd_ai_proposal_invoice',[id, actor.companyId],db),
scanPolicies:async(now)=>(await nativeFinanceReadAll<FinanceAiPolicy>('finance_rd_ai_due_policies', [now], db)).results,
claimPolicy:async(policy,now)=>(await nativeFinanceOwnerWriteSystem(db, policy.company_id, 'ai_stmt_14', [now + 60000,policy.company_id,policy.version,now])).first(),
scanInvoices:async(actor,kinds,day,policy)=>(await nativeFinanceReadAll<{id:string;version:number;kind:string;status:string;due_date:string}>('finance_rd_ai_scan_invoices', [actor.companyId,kinds.includes("invoice_review"),kinds.includes("collection_draft"),day,kinds.includes("payment_preparation"),policy.version], db)).results,
scanBank:async(actor,policy)=>(await nativeFinanceReadAll<{id:string}>('finance_rd_ai_bank_candidates', [actor.companyId,policy.version], db)).results,
scanPeriods:async(actor,day,kind,policy)=>(await nativeFinanceReadAll<{id:string}>('finance_rd_ai_due_periods',[actor.companyId,day,kind,policy.version],db)).results,
scanCharts:async(actor,day,policy)=>(await nativeFinanceReadAll<{id:string}>('finance_rd_ai_report_charts', [actor.companyId,policy.version,day], db)).results,
scanExisting:async(actor,input,policy,snapshot,day)=>nativeFinanceReadFirst('finance_rd_ai_proposal_by_source', [actor.companyId,input.kind,input.sourceId,policy.version,input.kind==="report_explanation",snapshot.version,input.kind==="report_explanation"?day:null,input.kind==="report_explanation"?day:null], db),
dailyExists:async(actor,day,policy)=>nativeFinanceReadFirst('finance_rd_ai_daily_exists', [actor.companyId,day,policy.version], db),
scanSucceeded:async(policy)=>{return (await nativeFinanceOwnerWriteSystem(db, policy.company_id, 'ai_stmt_15', [policy.company_id,policy.version])).run();},
scanFailed:async(policy,message,nextScan)=>{return (await nativeFinanceOwnerWriteSystem(db, policy.company_id, 'ai_stmt_16', [message,nextScan,policy.company_id,policy.version])).run();}}),draftStatements:async(facts:FinanceAiDraftPlan)=>{const {actor,id,invoiceId,input,key,row,policy,snapshot,provider}=facts;  return [
    policyGuard(db, key, policy), aiSnapshotGuard(db, key, provider),
    // The native command receipt is inserted before domain steps.
    nativeFinanceGuard('finance_guard_ai_source_revision', key, "finance-ai-source", [actor.companyId, snapshot.companyRevision + 1]),
    nativeFinanceGuard('finance_guard_ai_proposal_ready', key, "finance-ai-proposal", [id, actor.companyId, row.version]),
    await nativeFinanceOwnerWriteSystem(db, actor.companyId, 'ai_stmt_17', [key, Date.now(), id]),
    await event(db, actor, id, "apply_draft", { invoiceId, sourceHash: row.source_hash, sourceVersion: row.source_version, selectedAccounts: { debitAccountId: input.debitAccountId, creditAccountId: input.creditAccountId, taxAccountId: input.taxAccountId ?? null }, reason: input.aiReason }, key),
  ];
}};}
const readFinanceAiPolicy=(db:SqlDatabase,actor:WorkContext)=>nativeFinanceAi(db,{}).readFinanceAiPolicy(actor);
export const saveFinanceAiPolicy=(db:SqlDatabase,actor:WorkContext,env:BetaEnvironment,raw:unknown,key:string)=>nativeFinanceAi(db,env).saveFinanceAiPolicy(actor,raw,key);
export const queueFinanceAi=(db:SqlDatabase,actor:WorkContext,env:BetaEnvironment,raw:unknown,key:string)=>nativeFinanceAi(db,env).queueFinanceAi(actor,raw,key);
export const runFinanceAi=(db:SqlDatabase,env:BetaEnvironment,id:string,generate=generateProviderJson)=>nativeFinanceAi(db,env,generate).runFinanceAi(id);
export const drainFinanceAi=(db:SqlDatabase,env:BetaEnvironment)=>nativeFinanceAi(db,env).drainFinanceAi();
export const financeAiWorkspace=(db:SqlDatabase,actor:WorkContext,env:BetaEnvironment)=>nativeFinanceAi(db,env).financeAiWorkspace(actor);
export const dismissFinanceAi=(db:SqlDatabase,actor:WorkContext,id:string,input:{expectedVersion:number;reason:string},key:string)=>nativeFinanceAi(db,{}).dismissFinanceAi(actor,id,input,key);
export async function financeAiDraftApplication(db:SqlDatabase,actor:WorkContext,env:BetaEnvironment,id:string,invoiceId:string,input:FinanceAiDraftInput,key:string):Promise<SqlStatement[]>{const native=nativeFinanceAi(db,env);return await native.draftStatements(await native.financeAiDraftApplication(actor,id,invoiceId,input,key));}
export const applyFinanceAiDraft=(db:SqlDatabase,actor:WorkContext,id:string,raw:unknown,key:string)=>nativeFinanceAi(db,{}).applyFinanceAiDraft(actor,id,raw,key);
export const scanFinanceAi=(db:SqlDatabase,env:BetaEnvironment)=>nativeFinanceAi(db,env).scanFinanceAi();
