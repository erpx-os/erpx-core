import { nativeRuntimeStatement } from '@erpx/platform-runtime-ui/public/native/native-runtime-command';
import { applicationOrigin } from "@erpx/platform-runtime-ui/lib/application-origins";
import {holdingRoutingEnabled,activeHoldingHosts} from '@erpx/platform-runtime-ui/lib/holding-hosts';
import { drainProvisioning } from "@erpx/identity-access-server/public/technology";
import { drainPeopleLifecycle } from "@erpx/people-payroll-server/public/people-lifecycle-jobs";
import { drainDirectoryOperations } from "@erpx/identity-access-server/public/directory-operations";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/adapters/runtime/postgres";
import { drainSocialAgent } from "@erpx/collaboration-server/public/social-agent";
import { randomUUID } from 'node:crypto';
import { resourceSlots, registeredResources } from "@erpx/platform-runtime-ui/lib/holding-registry";
import { project, type EventMessage, type JobEnv } from "@erpx/workflow-server/public/job-projector";
import { drainExpenseAi } from "@erpx/people-payroll-server/public/expense-ai";
import { cleanupBetaResources } from "@erpx/manage-erpx-server/public/beta-maintenance";
import type { SqlDatabase } from "@erpx/platform-runtime-server/adapters/runtime/types";
import {runtimeJobEffects,type RuntimePendingEvent} from "@erpx/workflow-server/public/runtime-job-effects";
import {runtimeLegalJobHealthEffects} from "@erpx/legal-server/public/runtime-job-health-effects";
import { runNativeLegalWorker } from "@erpx/platform-runtime-server/adapters/runtime/native-legal-worker";
import {runtimeBetaSlotActive} from "@erpx/manage-erpx-server/public/runtime-active-slot-source";
import { jobsActiveHoldingBindingsSql, jobsHoldingBindingByIdSql, jobsUsageHoldingBindingsSql } from '../read-tail-sql';
import { withHolding } from '@erpx/platform-runtime-server/public/runtime/holding-scope';

// Native supervisor parity for the remaining sweeps: one named drain failure
// warns and never aborts the other drains or Holdings in the same sweep.
async function isolate(event:string,holdingId:string|undefined,task:()=>Promise<unknown>) {
  try { await task(); } catch (error) { console.warn(JSON.stringify({event,...(holdingId?{holdingId}:{}),code:error instanceof Error?error.message:String(error)})); }
}
export type PendingEvent = RuntimePendingEvent;
export async function claimJob(db: SqlDatabase, now = Date.now(), excludedSourceSql?: string, holdingId?: string): Promise<PendingEvent | null> {
  return runtimeJobEffects(db,excludedSourceSql,holdingId).claim(randomUUID(),now+90_000,now,now);
}
export async function runOne(env: JobEnv, holdingId: string, handler = project, excludedSourceSql?: string): Promise<boolean> {
  return withHolding(holdingId, () => runOneInHolding(env, holdingId, handler, excludedSourceSql));
}
async function runOneInHolding(env: JobEnv, holdingId: string, handler = project, excludedSourceSql?: string): Promise<boolean> {
  const { write } = registeredResources(env, holdingId), row = await claimJob(write, Date.now(), excludedSourceSql, holdingId);
  if (!row) return false;
  const renewal = setInterval(() => {
    void runtimeJobEffects(write, undefined, holdingId).renew(Date.now()+90_000,row.id,row.lease_token).catch(() => {});
  },15_000);
  try {
    const message: EventMessage = { holdingId,id:row.id,eventType:row.event_type,aggregateId:row.aggregate_id,aggregateVersion:row.aggregate_version,payload:JSON.parse(row.payload_json) };
    await handler(env,message);
    await runtimeJobEffects(write, undefined, holdingId).complete(Date.now(),Date.now(),row.id,row.lease_token);
  } catch (error) {
    const code = (error as { code?: string; name?: string }).code ?? (error instanceof Error ? error.name : 'JobError');
    // A failed failure-record must never escape runOne or lose the original
    // job_failed log: warn by name, then report the handler failure as usual.
    // The claimed row stays lease-guarded and reclaimable after expiry.
    try {
      await runtimeJobEffects(write, undefined, holdingId).failed(Date.now()+Math.min(60_000,1000*2**Math.min(row.attempts,6)),String(code).slice(0,64),row.attempts>=6?Date.now():null,row.id,row.lease_token);
    } catch (ackError) {
      const ackCode = String((ackError as { code?: string }).code ?? (ackError instanceof Error ? ackError.name : 'JobFailureRecordError')).slice(0,64);
      console.error(JSON.stringify({event:'job_failure_record_failed',holdingId,eventId:row.id,code:ackCode}));
    }
    console.error(JSON.stringify({event:'job_failed',holdingId,eventId:row.id,attempt:row.attempts,code}));
  } finally { clearInterval(renewal); }
  return true;
}
export async function activeSlots(env: JobEnv) {
  const active=[];
  for (const slot of resourceSlots(env)) {
    if (!slot.beta) { active.push(slot); continue; }
    // One beta slot's control-DB check must never abort every sweep that
    // resolves slots: warn by name and fail closed (skip only that slot).
    try { if (env.CONTROL_DB && await runtimeBetaSlotActive(env.CONTROL_DB,slot.id)) active.push(slot); }
    catch (error) { console.warn(JSON.stringify({event:'beta_slot_check_failed',holdingId:slot.id,code:error instanceof Error?error.message:String(error)})); }
  }
  return active;
}
export async function directoryWork(env: JobEnv) {
  const control=env.CONTROL_DB;
  const slots=await activeSlots(env);
  // The delivery module import sits outside every per-Holding drain; isolate
  // it so a failed load warns by name and the Holding drains below still run.
  if(control){
    await isolate('account_invitation_import_failed',undefined,async()=>{
      const delivery=await import("@erpx/identity-access-server/public/account-invitation-delivery");
      for(const slot of slots)await isolate('account_invitation_promotion_failed',slot.id,async()=>{await delivery.promoteAccountInvitationDeliveries(control,registeredResources(env,slot.id).write,slot.id);});
      await isolate('account_invitation_delivery_failed',undefined,async()=>{await delivery.deliverAccountInvitation(control,env);});
    });
    // Recovery delivery is its own named drain outside the invitation import
    // isolation, so a failed invitation-module load cannot skip it.
    await isolate('account_recovery_delivery_failed',undefined,async()=>{await (await import("@erpx/identity-access-server/public/account-recovery")).deliverAccountRecovery(control,env as JobEnv&{BETTER_AUTH_SECRET:string});});
  }
  for(const slot of slots) {
    // Resource/scope resolution sits outside each drain, so it is isolated
    // per Holding here: one Holding warns by name, the sweep continues.
    await isolate('directory_holding_failed',slot.id,async()=>{
      const db=registeredResources(env,slot.id).write as PostgresDatabase;
      await withHolding(slot.id, async () => {
        // Position GPO and user management reconciliation are owned by the
        // native jobs supervisor (`erpx-server jobs`); no TS process spawns them.
        if (!slot.beta) { await isolate('directory_operations_failed',slot.id,async()=>{await drainDirectoryOperations(db);}); await isolate('provisioning_failed',slot.id,async()=>{await drainProvisioning(db);}); }
      });
    });
  }
}
export async function posQueueWork(env: JobEnv) {
 for(const slot of await activeSlots(env))await isolate('pos_queue_failed',slot.id,async()=>{await withHolding(slot.id, async () => (await import("@erpx/pos-server/public/pos-stripe")).drainPos(registeredResources(env,slot.id).write as PostgresDatabase,slot.id));});
}
export async function scheduledWork(env: JobEnv) {
  // Native supervisor parity: every named drain is failure-isolated per
  // Holding. A drain failure warns by name and never aborts the rest of the
  // sweep, so one Holding cannot starve the drains behind it.
  const drain=async(event:string,holdingId:string,task:()=>Promise<unknown>)=>{try{await task();}catch(error){console.warn(JSON.stringify({event,holdingId,code:error instanceof Error?error.message:String(error)}));}};
  const slots=await activeSlots(env);
  for (const slot of slots) if (!slot.beta) await drain('people_lifecycle_failed',slot.id,async()=>{await drainPeopleLifecycle(registeredResources(env,slot.id).write as PostgresDatabase);});
  for (const slot of slots) {
    let write: ReturnType<typeof registeredResources>['write'];
    let files: ReturnType<typeof registeredResources>['files'];
    try { ({ write,files } = registeredResources(env,slot.id)); }
    catch (error) { console.warn(JSON.stringify({event:'scheduled_holding_failed',holdingId:slot.id,code:error instanceof Error?error.message:String(error)})); continue; }
    await drain('finance_due_drafts_failed',slot.id,async()=>{await (await import("@erpx/finance-server/public/finance-due-drafts")).drainFinanceDueDrafts(write,slot.id);});
    if (!slot.beta) {
      await drain('payroll_schedules_failed',slot.id,async()=>{await (await import("@erpx/people-payroll-server/public/payroll-readiness")).drainPayrollSchedules(write);});
      await drain('payroll_scheduled_previews_failed',slot.id,async()=>{await (await import("@erpx/people-payroll-server/public/payroll-readiness")).drainPayrollScheduledPreviews(write);});
    }
    if (!slot.beta) await drain('roster_coverage_failed',slot.id,async()=>{await (await import("@erpx/people-payroll-server/public/people-roster")).escalateRosterCoverage(write);});
    try { await withHolding(slot.id, async () => (await import("@erpx/people-payroll-server/public/leave-self-service")).runLeaveAccruals(write,new Date().toISOString().slice(0,10))); } catch (error) { console.warn(JSON.stringify({event:'leave_accruals_failed',holdingId:slot.id,code:error instanceof Error?error.message:String(error)})); }
    // Inventory Sales/Manufacturing reservation alert notices are owned by the
    // native inventory_reservation_alerts worker; no TS writer remains.
    // Quality due-soon/overdue escalation and notice routing are owned by the
    // native quality_alert_worker; no TS writer remains in this sweep.
    // Access-certification due-soon/overdue notices are owned by the native
    // identity_access_review_alerts worker; no TS writer remains.
    // Staff Work due-soon/overdue alerts are owned by the native
    // staff_task_alert_worker; no TS writer remains.
    // Inbox notice drain and operational metrics have no TS public surface;
    // no TS drain remains in this sweep.
    await drain('calendar_reminders_failed',slot.id,async()=>{await (await import("@erpx/work-projection-server/public/calendar/reminders")).drainCalendarReminders(write as PostgresDatabase);});
    // Generic web-push fanout and delivery are owned by the native
    // generic_push_worker; no TS drain remains in this sweep.
    // Executive generation is owned by the native executive-generation
    // worker; no TS drain remains in this sweep.
    // The AI/agent drains below use the same named isolation as every drain
    // above: a missing native transport warns by name, never aborts the sweep.
    for (const [event, task] of [
      ...(!slot.beta ? [[
        "evaluation_ai_failed",
        async () => withHolding(slot.id, async () => (await import("@erpx/people-payroll-server/public/people-evaluation-ai")).drainEvaluationAi(write, env)),
      ]] : []),
      ...(!slot.beta ? [[
        "finance_ai_failed",
        async () => withHolding(slot.id, async () => { const ai = await import("@erpx/finance-server/public/finance-ai"); await ai.scanFinanceAi(write, env); await ai.drainFinanceAi(write, env); }),
      ]] : []),
      ["social_agent_failed", () => withHolding(slot.id, () => drainSocialAgent(write, env, undefined, undefined, files, slot.id))],
    ] as [string, () => Promise<unknown>][]) {
      try { await task(); } catch (error) {
        console.warn(JSON.stringify({event, holdingId:slot.id, code:error instanceof Error?error.message:String(error)}));
      }
    }
    if(slot.beta) await drain('beta_cleanup_failed',slot.id,async()=>{await cleanupBetaResources(write,files,slot.id);});
  }
}
export { maintenance } from "./maintenance";

export async function expenseAiWork(env: JobEnv) {
  for (const slot of await activeSlots(env)) {
    await isolate('expense_ai_failed',slot.id,async()=>{const { write, files } = registeredResources(env, slot.id);await drainExpenseAi(write, files, env);});
  }
}

let usageProjectionNextAt = 0;
let usageHistoryBootstrapped = false;
export async function billingWork(env: JobEnv) {
  if(!env.CONTROL_DB)return;
  const controlDb=env.CONTROL_DB;
  const billingDrainOwner=typeof env.ERPX_BILLING_DRAIN_OWNER==='string'?env.ERPX_BILLING_DRAIN_OWNER:process.env.ERPX_BILLING_DRAIN_OWNER;
  if(billingDrainOwner===undefined||billingDrainOwner==='typescript') await isolate('billing_failed',undefined,async()=>{await (await import("@erpx/billing-server/public/billing-jobs")).drainBilling(env as import("@erpx/billing-server/public/billing-jobs").BillingJobEnv);});
  else if(billingDrainOwner!=='rust-sandbox') console.warn(JSON.stringify({event:'billing_drain_owner_misconfigured',code:'ERPX_BILLING_DRAIN_OWNER_INVALID'}));
  await isolate('billing_evidence_scans_failed',undefined,async()=>{
    const bindings=(await controlDb.prepare(jobsActiveHoldingBindingsSql)
      .all<{id:string;slug:string}>()).results
      .filter(binding=>resourceSlots(env).some(slot=>slot.id===binding.id));
    const hosts=new Map<string,{holdingId:string;hostname:string}>();
    for(const entry of activeHoldingHosts()) hosts.set(entry.holdingSlug,entry);
    const {nativeDrainBillingEvidenceScans}=await import("@erpx/billing-server/public/billing-attachments");
    for(const binding of bindings){
      const registered=hosts.get(binding.slug); if(!registered) continue;
      if(registered.holdingId!==binding.id){console.warn(JSON.stringify({event:'billing_evidence_scans_failed',holdingId:binding.id,code:'BILLING_EVIDENCE_TARGET_MISMATCH'}));continue;}
      const host=registered.hostname;
      try {
        const drained=await nativeDrainBillingEvidenceScans(new Headers(),binding.slug,host);
        if(drained.processed>0) console.warn(JSON.stringify({event:'billing_evidence_scans_drained',holdingId:binding.id,processed:drained.processed}));
      } catch(error) {
        const code=String((error as {code?:string}).code ?? (error instanceof Error?error.name:'BillingEvidenceScanError')).slice(0,64);
        console.warn(JSON.stringify({event:'billing_evidence_scans_failed',holdingId:binding.id,code}));
      }
    }
  });
  if(Date.now()>=usageProjectionNextAt) {
    try {
      const bindings=(await env.CONTROL_DB.prepare(jobsUsageHoldingBindingsSql)
        .all<{id:string;slug:string;displayName:string}>()).results
        .filter(binding=>resourceSlots(env).some(slot=>slot.id===binding.id));
      const projection=await import("@erpx/commercial-server/public/usage-projection");
      const recent=await projection.refreshRecentUsageProjections(env.CONTROL_DB,bindings);
      const history=usageHistoryBootstrapped
        ? {refreshed:0,unavailable:[] as string[]}
        : await projection.bootstrapUsageProjectionHistory(env.CONTROL_DB,bindings);
      const unavailable=[...recent.unavailable,...history.unavailable];
      if(!history.unavailable.length)usageHistoryBootstrapped=true;
      usageProjectionNextAt=Date.now()+(unavailable.length?5*60_000:60*60_000);
      if(unavailable.length)console.warn(JSON.stringify({event:"usage_projection_partial",unavailable}));
    } catch(error) {
      usageProjectionNextAt=Date.now()+5*60_000;
      console.warn(JSON.stringify({event:"usage_projection_failed",code:error instanceof Error?error.name:"ProjectionError"}));
    }
  }
  await isolate('billing_heartbeat_failed',undefined,async()=>{
    const heartbeatHolding = (await activeSlots(env))[0]?.id;
    if (heartbeatHolding)
      await withHolding(heartbeatHolding, () =>
        nativeRuntimeStatement('runtime_stmt_19', { companyId: '', now: Date.now(), actor: undefined })
          .bind(Date.now())
          .run(),
      );
  });
}

let attachmentCleanupAt = 0;
function trustedHoldingSlug(holdingId: string): string {
  let slugs: string[] = [];
  try {
    const parsed = JSON.parse(process.env.ERPX_NATIVE_FILES_CONFIG ?? "") as { holdings?: unknown };
    if (parsed && typeof parsed === "object" && Array.isArray(parsed.holdings)) slugs = [...new Set(parsed.holdings.flatMap(entry => entry && typeof entry === "object" && "holdingId" in entry && entry.holdingId === holdingId && "holdingSlug" in entry && typeof entry.holdingSlug === "string" && entry.holdingSlug ? entry.holdingSlug : []))];
  } catch { slugs = []; }
  if (slugs.length > 1) throw new Error(`HOLDING_SLUG_AMBIGUOUS:${holdingId}`);
  const slug = slugs[0];
  if (!slug) throw new Error(`HOLDING_SLUG_UNRESOLVED:${holdingId}`);
  return slug;
}
export async function attachmentWork(env: JobEnv) {
  let attachments: Awaited<typeof import("@erpx/files-server/public/attachments/service")>;
  try { attachments = await import("@erpx/files-server/public/attachments/service"); }
  catch (error) { console.error(JSON.stringify({event:'attachment_import_failed',code:error instanceof Error?error.message:String(error)})); return; }
  const cleanupDue = Date.now() - attachmentCleanupAt >= 60 * 60_000;
  let cleaned = false;
  let cleanupFailed = false;
  for (const slot of await activeSlots(env)) {
    try {
      const { write, files } = registeredResources(env, slot.id);
      const feature = await import("@erpx/files-server/public/attachments/feature");
      const selector = feature.attachmentsV2Enabled() && !feature.attachmentUploadsFrozen() ? {holdingId:slot.id,holdingSlug:trustedHoldingSlug(slot.id)} : undefined;
      for (let processed = 0; processed < 25 && await attachments.drainAttachmentScans(write, files, undefined, selector); processed++);
      if (cleanupDue) {
        await attachments.cleanupAttachmentDrafts(write, files, selector);
        cleaned = true;
      }
    } catch (error) {
      cleanupFailed = true;
      console.error(JSON.stringify({
        event: "attachment_work_failed",
        holdingId: slot.id,
        code: error instanceof Error ? error.message.slice(0, 160) : "AttachmentWorkError",
      }));
    }
  }
  // A Holding whose cleanup failed retries on the next pulse; the hourly
  // timestamp only advances when every due cleanup succeeded.
  if (cleanupDue && cleaned && !cleanupFailed) attachmentCleanupAt = Date.now();
}

export async function pmsWork(env: JobEnv) {
 for (const slot of await activeSlots(env)) if (!slot.beta) {
  // Scope/resource setup and routing-origin resolution sit outside each
  // drain; isolate them per Holding so one unavailable Holding warns by
  // name and never aborts the PMS sweep.
  await isolate('pms_holding_failed',slot.id,async()=>{const holdingOrigins=holdingRoutingEnabled(process.env)?{holdingOrigins:Object.fromEntries(activeHoldingHosts().map(host=>[host.holdingSlug,`https://${host.hostname}`]))}:{};await withHolding(slot.id, async () => {
   const db=registeredResources(env,slot.id).write as PostgresDatabase;
   await isolate('pms_failed',slot.id,async()=>{await (await import("../../../../../../modules/pms/server/src/public/pms")).drainPms(db);});
   await isolate('pms_booking_payments_failed',slot.id,async()=>{await (await import("@erpx/pms-server/public/native-public-booking-command")).nativeDrainBookingPaymentsCommand(new Headers(),slot.id);});
   await isolate('pms_stripe_payments_failed',slot.id,async()=>{await (await import("@erpx/pms-server/public/pms-stripe")).drainPmsStripePayments(db);});
   await isolate('pms_booking_emails_failed',slot.id,async()=>{
     const booking=await import("@erpx/pms-server/public/pms-booking");
     const {simulationBookingEmailProvider}=await import("@erpx/pms-server/public/simulation-email");
     await booking.deliverBookingEmails(db,{...holdingOrigins,secret: String(env.BETTER_AUTH_SECRET),origin: applicationOrigin("booking",String(env.ERPX_PUBLIC_ORIGIN))!,apiKey:typeof env.RESEND_API_KEY === "string" ? env.RESEND_API_KEY : undefined,from:typeof env.RESEND_FROM === "string" ? env.RESEND_FROM : undefined},simulationBookingEmailProvider(env));
   });
   });});
 }

}

export async function legalWork(env: JobEnv) {
  const legalDocumentsOwner = typeof env.ERPX_LEGAL_DOCUMENTS_OWNER === 'string' ? env.ERPX_LEGAL_DOCUMENTS_OWNER : process.env.ERPX_LEGAL_DOCUMENTS_OWNER;
  const documentsInTypeScript = legalDocumentsOwner === undefined || legalDocumentsOwner === 'typescript';
  if (!documentsInTypeScript && legalDocumentsOwner !== 'rust') console.warn(JSON.stringify({ event: 'legal_documents_owner_misconfigured', code: 'ERPX_LEGAL_DOCUMENTS_OWNER_INVALID' }));
  for (const slot of await activeSlots(env)) {
    let resources: ReturnType<typeof registeredResources>;
    try { resources = registeredResources(env,slot.id); }
    catch (error) {
      console.error(JSON.stringify({event:'legal_holding_unavailable',holdingId:slot.id,
        code:String((error as {code?:string}).code ?? 'LEGAL_RESOURCES_UNAVAILABLE').slice(0,64)}));
      continue;
    }
    const { write, files } = resources;
    const tasks: [string, () => Promise<unknown>][] = [
      ['reminders', async () => (await import("@erpx/legal-server/public/legal/jobs")).legalReminders(write, slot.id)],
      ['invitations', async () => (await import("@erpx/legal-server/public/legal/invitations")).drainLegalInvitations(write,env)],
      ...(documentsInTypeScript ? [['documents', async () => runNativeLegalWorker(slot.id)] as [string, () => Promise<unknown>]] : []),
      ['ai', async () => (await import("@erpx/legal-server/public/legal/jobs")).drainLegalAi(write,env)],
      ['sources', async () => {
        if (!env.CONTROL_DB) return;
        const binding = await env.CONTROL_DB.prepare(
          jobsHoldingBindingByIdSql,
        ).bind(slot.id).first<{ holding_id: string; slug: string; display_name: string }>();
        if (!binding) return;
        return (await import("@erpx/legal-server/public/legal/law-corpus")).drainLegalSourceChecks(
          write, files,
          { holdingId: binding.holding_id, holdingSlug: binding.slug, holdingName: binding.display_name },
        );
      }],
    ];
    // Destruction is invoked explicitly by isolated rehearsals. The recurring
    // v1 worker retains evidence in every environment.
    await Promise.allSettled(tasks.map(async ([task, run]) => {
      const now = Date.now();
      const renewal = setInterval(() => {
        void runtimeLegalJobHealthEffects(write,slot.id).renew(Date.now(),task).catch(() => {});
      },15_000);
      try {
        await runtimeLegalJobHealthEffects(write,slot.id).started(task,now);
        await run();
        await runtimeLegalJobHealthEffects(write,slot.id).succeeded(Date.now(),Date.now(),task);
      } catch (error) {
        const code = String((error as {code?: string}).code ?? (error instanceof Error ? error.name : 'LegalJobError')).slice(0,64);
        console.error(JSON.stringify({event:'legal_work_failed',holdingId:slot.id,task,code}));
        await runtimeLegalJobHealthEffects(write,slot.id).failed(Date.now(),code,task).catch(() => {});
      } finally { clearInterval(renewal); }
    }));
  }
}
