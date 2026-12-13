import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import { nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { expenseAiProposals, expenseAiExisting, expenseAiProposalRow, expenseAiLease, expenseAiQueued } from './pp-read-tail-r66-native';
import { ppRd43AiReservationProjection } from './pp-read-tail-r43-sources';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {peoplePackageEnforcementMode,readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {captureExpenseQueueActor,withExpensePurchasedRead,withExpensePurchasedCommand,expenseFinalRead} from "@erpx/people-payroll-server/adapters/expense-purchases";
import {withExpenseAiPurchasedClaim,withExpenseAiPurchasedMutation,expenseJobUnavailable} from "@erpx/people-payroll-server/adapters/expense-ai-purchases";
import { hospitalityOwnerProjectionSources as agentProjectionSources } from "@erpx/agent-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as commerceProjectionSources } from "@erpx/commerce-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as financeProjectionSources } from "@erpx/finance-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as manage_erpxProjectionSources } from "@erpx/manage-erpx-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as recordsProjectionSources } from "@erpx/records-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as runtimeProjectionSources } from "@erpx/platform-runtime-server/public/hospitality-owner-projection-sources";
import { expenseNativeEffects as workflowExpenseEffects } from "@erpx/workflow-server/public/expense-native-effects";
import { createQueueExpenseAi, createRunExpenseAi, createDrainExpenseAi, type ExpenseAiJob, type ExpenseAiUsage } from "@erpx/people-payroll-server/application/expense-ai-jobs";
import { expenseAiInstruction } from "@erpx/people-payroll-server/domain/expense-ai-processing";
import { expenseCommandPort, expenseMutation } from "@erpx/people-payroll-server/adapters/expense-command-port";
import { createExpenseAiStatus } from "@erpx/people-payroll-server/application/expense-ai-status";
/** Native Expense adapter; preserves legacy persistence and command semantics. */
import {aiRequestQuotaLock} from "@erpx/agent-server/public/ai-quota";
import {requireJobAuthority} from "@erpx/identity-access-server/public/iam-jobs";
import { sha256 as aiSessionHash } from "@erpx/platform-runtime-server/public/crypto";
import { isTransactionalSqlDatabase, type SqlDatabase, type FileStore } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { assertProductionModuleEnabled, productionFeatureGuard } from "@erpx/pms-server/public/feature-availability";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {nativePpGuard,nativePpLock} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_LOCK_EXPENSE_AI_POLICY_ROW} from './pp-lock-tail-r68-native';
import type { StaffActor } from "@erpx/operations-server/public/staff-policy";
import type { BetaEnvironment } from "@erpx/manage-erpx-server/public/beta-config";
import { expenseAuthoritySnapshot } from "@erpx/people-payroll-server/adapters/expense-routing";
import {
  expenseAiSource,
  expenseAiAllowed,
  type AiClaim,
} from "@erpx/people-payroll-server/public/expense-ai-source";
import {
  resolveAiProvider,
  aiSnapshotGuard,
  aiUsageStatement,
  type AiProviderSnapshot,
} from "@erpx/agent-server/public/ai-providers";
import { generateProviderJson, withAiGatewayScope, type AiMessage } from "@erpx/agent-server/public/ai-transport";
type Providers = { text: AiProviderSnapshot; image: AiProviderSnapshot };
type Proposal = {
  id: string;
  company_id: string;
  expense_id: string;
  payment_draft_id: string | null;
  stage: string;
  source_version: number;
  evidence_digest: string;
  provider_json: string;
  state: string;
  result_json: string | null;
  error: string | null;
  requested_by: string;
  actor_json: string | null;
  finance_policy_version: number | null;
  attempts: number;
  claim_until: number | null;
  lease_token: string | null;
};
async function providers(
  db: SqlDatabase,
  companyId: string,
  env: BetaEnvironment,
) {
  const [text, image] = await Promise.all([
    resolveAiProvider(db, companyId, env, "text"),
    resolveAiProvider(db, companyId, env, "image"),
  ]);
  return {
    text,
    image,
    snapshot: {
      text: text.snapshot,
      image: image.snapshot,
    } satisfies Providers,
  };
}
function providerGuards(db: SqlDatabase, key: string, snapshot: Providers) {
  return [
    aiSnapshotGuard(db, key, snapshot.text, "ai-text-revision"),
    aiSnapshotGuard(db, key, snapshot.image, "ai-image-revision"),
  ];
}

async function receiptPolicy(db: SqlDatabase, companyId: string, version?: number | null) {
  if (version == null) return null;
  const policy = (await nativePeoplePayrollReadAll<{version:number;timezone:string;daily_limit:number;monthly_limit:number}>('people_payroll_rd_expense_ai_policy',[companyId,version],db)).results[0];
  if (!policy) throw new ApiError(409,"AI_STALE","The Company Finance AI policy changed. Prepare receipt suggestions manually or review the policy.");
  await assertProductionModuleEnabled(db,companyId,"finance");
  return policy;
}
function receiptPolicyGuards(db: SqlDatabase, companyId: string, version: number | null | undefined, key: string) {
  return version == null ? [] : [...productionFeatureGuard(db,key,companyId,"finance"),nativePpGuard("pp_guard_expense_receipt_policy",key,"receipt-finance-policy",[companyId,version])];
}

/** Provider resolution and persistence remain bound to the caller's native database. */
function nativeExpenseAiStatus(db: SqlDatabase, env: BetaEnvironment) {
  return createExpenseAiStatus<StaffActor, AiClaim>({
    source: (actor, id, paymentId) => expenseAiSource(db, actor.companyId, id, paymentId),
    allowed: (actor, claim, paymentId) => expenseAiAllowed(db, actor, claim, paymentId),
    async proposals(actor, id, paymentId) {
      return (await expenseAiProposals<Proposal>(db, id, actor.companyId, paymentId)).results;
    },
    async providerConfiguration(actor) {
      try {
        const configuration = await providers(db, actor.companyId, env);
        return { snapshot: JSON.stringify(configuration.snapshot), unavailable: null };
      } catch (error) {
        return { snapshot: null, unavailable: error instanceof ApiError ? error.message : "AI is unavailable. Continue manually." };
      }
    },
    async financePolicyVersion(actor) {
      const policy = (await nativePeoplePayrollReadAll<{ version: number }>('people_payroll_rd_expense_ai_policy_version',[actor.companyId],db)).results[0];
      return policy?.version;
    },
  });
}
export async function expenseAiStatus(db: SqlDatabase, actor: StaffActor, env: BetaEnvironment, id: string, paymentId: string | null) {
  return withExpensePurchasedRead(db,actor,async database=>{const result=await nativeExpenseAiStatus(database,env)(actor,id,paymentId),mode=await peoplePackageEnforcementMode();if(mode==='disabled')return result;const access=await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'people.expenses'});return {...result,allowed:result.allowed&&access.newWork};});
}
/** One native database/transaction owns the proposal, quota and command receipt. */
function originalNativeExpenseAiQueue(db: SqlDatabase, env: BetaEnvironment) {
  return createQueueExpenseAi({
    ...expenseCommandPort<StaffActor>(db),
    captureActor: actor => captureExpenseQueueActor(db, actor),
    financePolicy: (companyId, version) => receiptPolicy(db, companyId, version),
    async enabled(companyId) { await assertProductionModuleEnabled(db, companyId, "people_payroll"); },
    authority: companyId => expenseAuthoritySnapshot(db, companyId),
    source: async (companyId, id, paymentId) => { const native = await expenseAiSource(db, companyId, id, paymentId); return { ...native, native }; },
    allowed: (actor, claim, paymentId) => expenseAiAllowed(db, actor, claim, paymentId),
    configuration: async companyId => { const native = await providers(db, companyId, env); return { snapshot: JSON.stringify(native.snapshot), native }; },
    existing: async (actor, id, input, source, configuration) => (await expenseAiExisting<{ id: string; state: string }>(
      db, actor.companyId, id, input.paymentId, source.claim.workflow_stage, source.sourceVersion, source.digest, configuration.snapshot, JSON.stringify(actor),
    )).results[0] ?? null,
    now: Date.now,
    month: now => new Date(now).toISOString().slice(0, 7),
    async quota(actor, month, now) { return (await nativePeoplePayrollReadAll<{ used: number; allowance: number; busy: number }>('people_payroll_rd_expense_ai_quota',[actor.companyId,month,actor.companyId,month,actor.companyId,actor.companyId,now],db)).results[0]; },
    async prepareQueue(actor, id, input, key, capturedSource, capturedConfiguration, financePolicy, capturedAuthority, existing, now, month) {
      const source = capturedSource.native as Awaited<ReturnType<typeof expenseAiSource>>;
      const configuration = capturedConfiguration.native as Awaited<ReturnType<typeof providers>>;
      const authority = capturedAuthority as Awaited<ReturnType<typeof expenseAuthoritySnapshot>>;
      const proposalId = `expense-ai-${key}`, snapshot = JSON.stringify(configuration.snapshot);
      return expenseMutation({ id, proposalId, state: "queued" }, [
      ...(financePolicy ? [nativePpLock(PP_LOCK_EXPENSE_AI_POLICY_ROW,[actor.companyId]).withContext({db}), nativePpGuard("pp_guard_expense_ai_budget",key,"receipt-finance-budget",[financePolicy.timezone,actor.companyId,new Intl.DateTimeFormat("en-CA",{timeZone:financePolicy.timezone,year:"numeric",month:"2-digit",day:"2-digit"}).format(new Date(now)),financePolicy.daily_limit,actor.companyId,month,financePolicy.monthly_limit])] : []),
      ...receiptPolicyGuards(db,actor.companyId,input.financePolicyVersion,key),
      authority.guard(key),
      ...source.guards(key),
      ...providerGuards(db, key, configuration.snapshot),
      aiRequestQuotaLock(db,actor.companyId),
      nativePpGuard("pp_guard_expense_ai_quota", key, "ai-quota", [actor.companyId, month, actor.companyId, month, actor.companyId, actor.companyId, now, actor.userId, now - 60000]),
      ...(existing?.state === "ready" && input.retry ? [nativePpStatement('pp_expense_ai_stmt_1').bind(now, existing.id, actor.companyId)] : []),
      nativePpStatement('pp_expense_ai_stmt_2')
        .bind(
          proposalId,
          actor.companyId,
          id,
          input.paymentId,
          source.claim.workflow_stage,
          source.sourceVersion,
          source.digest,
          snapshot,
          actor.userId,
          now,
          now,
          JSON.stringify(actor),
          input.financePolicyVersion ?? null,
        ),
      nativePpStatement('pp_expense_ai_stmt_3')
        .bind(
          proposalId,
          actor.companyId,
          actor.userId,
          month,
          now + 15 * 60000,
          now,
        ),
    ]);
    },
  });
}
export async function queueExpenseAi(db: SqlDatabase, actor: StaffActor, env: BetaEnvironment, id: string, input: { paymentId: string | null; expectedVersion: number; retry: boolean; financePolicyVersion?: number }, key: string) {
  return withExpensePurchasedCommand(db,actor,{key,purpose:"new-work"},tx => nativeExpenseAiQueue(tx, env)(actor, id, input, key));
}
const encode = (buffer: ArrayBuffer) => {
  let text = "";
  for (const byte of new Uint8Array(buffer)) text += String.fromCharCode(byte);
  return btoa(text);
};
/** A queue job reads at most two image pages per provider call and never performs a business transition. */
function expenseAiUsageStatements(db: SqlDatabase, id: string, lease: string, row: ExpenseAiJob, actor: StaffActor | null, usage: ExpenseAiUsage, status: "succeeded" | "failed") {
  const snapshot = JSON.parse(row.provider_json) as Providers;
  return (["image", "text"] as const).filter(kind => usage[kind].attempted).map(kind => aiUsageStatement(db, `${id}:${lease}:${kind}`, snapshot[kind], "expense", status, usage[kind].input, usage[kind].output, actor?.branchId ?? null));
}
/** Timers, file bytes, provider protocols and atomic lease-guarded batches are native effects. */
function nativeExpenseAiWorker(db: SqlDatabase, files: FileStore, env: BetaEnvironment, generate = generateProviderJson) {
  return createRunExpenseAi({
    error: violation => new ApiError(violation.status, violation.code, violation.message),
    async claim(id) {
      try { return await withExpenseAiPurchasedClaim(db,id,async database=>{
      const db=database;
      const now = Date.now(), lease = crypto.randomUUID();
      const claimed = await nativePpStatement('pp_expense_ai_stmt_4')
        .bind(lease, now + 120000, now, id, now).run();
      if (claimed.meta.changes !== 1) return null;
      const row = (await expenseAiProposalRow<Proposal>(db, id)).results[0] ?? null;
      if (!row) return null;
      return { row, lease };
      }); } catch(error) { if(expenseJobUnavailable(error))return null;throw error; }
    },
    renewal(id, lease) {
      let renewing: Promise<void> | null = null;
      const renewal = setInterval(() => {
        if (renewing) return;
        renewing = nativePpStatement('pp_expense_ai_stmt_5')
          .bind(Date.now() + 120000, id, lease).run().then(() => {}).catch(() => {}).finally(() => { renewing = null; });
      }, 30000);
      return async () => { clearInterval(renewal); await renewing; };
    },
    async enabled(companyId) { await assertProductionModuleEnabled(db, companyId, "people_payroll"); },
    authorize: requireJobAuthority,
    financePolicy: (companyId, version) => receiptPolicy(db, companyId, version),
    authority: companyId => expenseAuthoritySnapshot(db, companyId),
    source: async (companyId, id, paymentId) => { const native = await expenseAiSource(db, companyId, id, paymentId); return { ...native, native }; },
    configuration: async companyId => { const native = await providers(db, companyId, env); return { snapshot: JSON.stringify(native.snapshot), native }; },
    allowed: (actor, claim, paymentId) => expenseAiAllowed(db, actor, claim, paymentId,"settle-existing"),
    async accounts(companyId) { return (await nativePeoplePayrollReadAll<{ id: string; name: string; currency: string }>('people_payroll_rd_expense_ai_accounts',[companyId],db)).results; },
    async periods(companyId) { return (await nativePeoplePayrollReadAll<{ id: string }>('people_payroll_rd_expense_ai_periods',[companyId],db)).results; },
    async renew(id, lease) { await withExpenseAiPurchasedMutation(db,id,async database=>{await nativePpStatement('pp_expense_ai_renew').bind(Date.now()+120000,id,lease).run();}); },
    async imageContent(context, batch) {
      const content: Exclude<AiMessage["content"], string> = [
          {
            type: "text",
            text: JSON.stringify({
              context,
              pages: batch.map((p) => ({
                attachmentId: p.attachmentId,
                page: p.page,
                name: p.name,
              })),
            }),
          },
        ];
      for (const page of batch) {
        const file = await files.get(page.key);
        if (!file || file.size > 2 * 1024 * 1024)
          throw new ApiError(
            503,
            "AI_DOCUMENT_UNAVAILABLE",
            "An evidence page is unavailable. Continue manually or retry.",
          );
        content.push({
          type: "image_url",
          image_url: {
            url: `data:${page.mediaType};base64,${encode(await file.arrayBuffer())}`,
          },
        });
      }
      return content;
    },
    async extract(capturedConfiguration, row, actor, lease, offset, capturedContent) {
      const configuration = capturedConfiguration.native as Awaited<ReturnType<typeof providers>>;
      const content = capturedContent as Exclude<AiMessage["content"], string>, instruction = expenseAiInstruction, id = row.id;
      return generate(
        { ...withAiGatewayScope(configuration.image.endpoint,`${id}:${lease}:image:${offset}`,"expense",actor?.branchId??null,`${id}:${lease}:image`), sessionId: await aiSessionHash(`expense:${row.company_id}:${id}`) },
        [
          { role: "system", content: instruction },
          { role: "user", content },
        ],
        6000,
      );
    },
    async consolidate(capturedConfiguration, row, actor, lease, context, partial) {
      const configuration = capturedConfiguration.native as Awaited<ReturnType<typeof providers>>;
      const instruction = expenseAiInstruction, id = row.id;
      return generate(
        { ...withAiGatewayScope(configuration.text.endpoint,`${id}:${lease}:text`,"expense",actor?.branchId??null), sessionId: await aiSessionHash(`expense:${row.company_id}:${id}`) },
        [
          {
            role: "system",
            content:
              instruction +
              " Consolidate the extracted batches. Conflicting field values must remain null and be listed in conflicts. Never pick an unsupported winner.",
          },
          {
            role: "user",
            content: JSON.stringify({ context, extractions: partial }),
          },
        ],
        4000,
      );
    },
    async complete(id, lease, row, actor, capturedAuthority, capturedSource, result, inputTokens, outputTokens, usage) {
      const apply=async(database:SqlDatabase,authority:Awaited<ReturnType<typeof expenseAuthoritySnapshot>>,source:Awaited<ReturnType<typeof expenseAiSource>>)=>{
      const snapshot = JSON.parse(row.provider_json) as Providers;
      const run=async(tx:SqlDatabase)=>executeWithNativeEffects(tx, await Promise.all([
      ...receiptPolicyGuards(tx,row.company_id,row.finance_policy_version,lease),
      ...productionFeatureGuard(tx,lease,row.company_id,"people_payroll"),
      nativePpGuard("pp_guard_expense_ai_job_lease", lease, "job-lease", [id, lease]),
      authority.guard(lease),
      ...source.guards(lease),
      ...providerGuards(tx, lease, snapshot),
      nativePpStatement('pp_expense_ai_stmt_6')
        .bind(JSON.stringify(result), Date.now(), id),
      nativePpStatement('pp_expense_ai_stmt_7')
        .bind(inputTokens, outputTokens, id),
      ...expenseAiUsageStatements(tx, id, lease, row, actor, usage, "succeeded"),
      workflowExpenseEffects(tx).clearAssertions({commandId:lease}),
    ]), {db:tx,companyId:row.company_id,key:lease,now:Date.now()});if(isTransactionalSqlDatabase(database))await database.transaction(run);else await run(database);
      };
      if(await peoplePackageEnforcementMode()==='disabled')return apply(db,capturedAuthority as Awaited<ReturnType<typeof expenseAuthoritySnapshot>>,capturedSource.native as Awaited<ReturnType<typeof expenseAiSource>>);
      await withExpenseAiPurchasedMutation(db,id,async database=>{
       const authority=await expenseAuthoritySnapshot(database,row.company_id),source=await expenseAiSource(database,row.company_id,row.expense_id,row.payment_draft_id),originalAuthority=capturedAuthority as Awaited<ReturnType<typeof expenseAuthoritySnapshot>>;
       if(JSON.stringify(authority.args)!==JSON.stringify(originalAuthority.args)||source.digest!==capturedSource.digest||!await expenseAiAllowed(database,actor,source.claim,row.payment_draft_id,'settle-existing'))throw new ApiError(409,'AI_STALE','The original Expense source or queued authority changed before completion.');
       await apply(database,authority,source);
       expenseFinalRead(database,actor,async()=>{
        if((await expenseAiSource(database,row.company_id,row.expense_id,row.payment_draft_id)).digest!==source.digest||JSON.stringify((await providers(database,row.company_id,env)).snapshot)!==row.provider_json||!(await nativePeoplePayrollReadAll<{allowed:boolean}>('people_payroll_rd_expense_authority_probe',authority.args,database)).results[0]?.allowed)throw new ApiError(409,'AI_STALE','The original Expense source changed during completion.');
       });
      });
    },
    errorFacts: error => ({ code: error instanceof ApiError ? error.code : null, message: error instanceof ApiError ? error.message : null, constraint: /constraint/i.test(String(error)) }),
    async holdsLease(id, lease) { return Boolean((await expenseAiLease<Record<string, unknown>>(db, id, lease)).results[0]); },
    async fail(id, lease, row, actor, stale, message, inputTokens, outputTokens, usage) {
      const run=async(tx:SqlDatabase)=>executeWithNativeEffects(tx, await Promise.all([
      nativePpGuard("pp_guard_expense_ai_job_lease", lease, "failed-job-lease", [id, lease]),
      nativePpStatement('pp_expense_ai_stmt_8')
        .bind(stale ? "stale" : "failed", message, Date.now(), id, lease),
      nativePpStatement('pp_expense_ai_stmt_9')
        .bind(inputTokens, outputTokens, id),
      ...expenseAiUsageStatements(tx, id, lease, row, actor, usage, "failed"),
      workflowExpenseEffects(tx).clearAssertions({commandId:lease}),
    ]), {db:tx,companyId:row.company_id,key:lease,now:Date.now()});if(isTransactionalSqlDatabase(db))await db.transaction(run);else await run(db);
    },
  });
}
export async function runExpenseAi(db: SqlDatabase, files: FileStore, env: BetaEnvironment, id: string, generate = generateProviderJson) {
  return nativeExpenseAiWorker(db, files, env, generate)(id);
}
export async function drainExpenseAi(db: SqlDatabase, files: FileStore, env: BetaEnvironment, expenseId?: string) {
  return createDrainExpenseAi({
    async queued(id) { return (await expenseAiQueued<{ id: string }>(db, Date.now(), id ?? null)).results.map(row => row.id); },
    run: nativeExpenseAiWorker(db, files, env),
  })(expenseId);
}

function nativeExpenseAiQueue(db: SqlDatabase, env: BetaEnvironment){return (...args:Parameters<ReturnType<typeof originalNativeExpenseAiQueue>>)=>withExpensePurchasedCommand(db,args[0],{key:args[3],purpose:"new-work"},database=>originalNativeExpenseAiQueue(database, env)(...args));}
