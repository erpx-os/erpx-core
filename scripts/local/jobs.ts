import { spawn, type ChildProcess } from "node:child_process";
// Finance predicate retired to its native owner
// (modules/finance/server/src/public/field_outbox_quarantine.sql);
// keep this verbatim copy in lockstep with that .sql.
const financeCustomerOutbox="(((e.event_type='finance.party.create' AND EXISTS(SELECT 1 FROM command_receipts r WHERE r.command_id=e.command_id AND jsonb_exists(CASE WHEN r.result_json IS JSON OBJECT THEN r.result_json::jsonb ELSE '{}'::jsonb END,'_serviceCustomerPreparation'))) OR (e.event_type='finance.invoice.post' AND EXISTS(SELECT 1 FROM finance_invoices i WHERE i.id=e.aggregate_id AND i.source_type='field_service'))) OR ((e.aggregate_type='finance_payment' AND e.event_type IN('finance.payment.create','finance.payment.approve','finance.payment.release','finance.payment.confirm') AND erpx_finance_field_payment_owned(e.aggregate_id)) OR (e.aggregate_type='finance_bank' AND e.event_type='finance.bank.import' AND erpx_finance_field_statement_owned(e.aggregate_id)))) OR (e.aggregate_type='flow_assign' AND e.event_type='flow.assign' AND erpx_finance_field_invoice_owned(e.aggregate_id,NULL))\n OR (EXISTS(SELECT 1 FROM command_receipts r WHERE r.command_id=e.command_id AND jsonb_exists(CASE WHEN r.result_json IS JSON OBJECT THEN r.result_json::jsonb ELSE '{}'::jsonb END,'_servicePartsPrerequisite'))) OR (e.event_type='finance.service-no-charge.confirm' AND erpx_finance_field_invoice_owned(e.aggregate_id,NULL)) OR (EXISTS(SELECT 1 FROM command_receipts r WHERE r.command_id=e.command_id AND r.operation='finance.service-no-charge.confirm' AND erpx_finance_field_invoice_owned(r.record_id,r.authority_json::jsonb->>'companyId'))) OR (\n (e.event_type='finance.journal.post' AND erpx_finance_field_journal_owned(e.aggregate_id,NULL))\n OR EXISTS(SELECT 1 FROM command_receipts r WHERE r.command_id=e.command_id AND r.operation='finance.journal.post'\n  AND erpx_finance_field_journal_owned(r.record_id,r.authority_json::jsonb->>'companyId'))\n OR (\n  ((e.event_type='flow.assign' AND e.aggregate_type='flow_assign' AND erpx_finance_field_journal_owned(e.aggregate_id,NULL))\n   OR EXISTS(SELECT 1 FROM command_receipts r WHERE r.command_id=e.command_id AND r.operation='flow.assign'\n    AND erpx_finance_field_journal_owned(r.record_id,r.authority_json::jsonb->>'companyId')))\n  AND NOT (\n   (SELECT count(*) FROM flow_events all_events WHERE all_events.command_id=e.command_id)=1\n   AND EXISTS(SELECT 1 FROM flow_events f JOIN command_receipts r ON r.command_id=f.command_id\n    WHERE f.command_id=e.command_id AND f.kind IN('expense','leave','staff_task','request','stock_count','transfer','order','invoice','payroll','record')\n     AND f.action='assign' AND f.record_id=e.aggregate_id AND f.record_version=e.aggregate_version\n     AND f.company_id=e.payload_json::jsonb->>'companyId' AND f.actor_user_id=r.actor_id\n     AND r.operation='flow.assign' AND r.record_id=f.record_id AND r.authority_json::jsonb->>'companyId'=f.company_id\n     AND e.payload_json::jsonb->>'id'=e.aggregate_id AND e.payload_json::jsonb->'version'=to_jsonb(e.aggregate_version))\n  )\n )\n)\n";
// Files predicate retired to its native owner
// (modules/files/server/src/public/field_outbox_quarantine.sql);
// keep this verbatim copy in lockstep with that .sql.
const filesOutbox="e.event_type IN ('attachment.set.create','attachment.record.bind')\nAND EXISTS(SELECT 1 FROM attachment_sets s WHERE erpx_files_native_target_owned(s.target_type,s.target_id)\n AND (s.bound_command_id=e.command_id\n  OR EXISTS(SELECT 1 FROM attachment_events origin WHERE origin.set_id=s.id AND origin.action='set.native-origin' AND origin.details_json::jsonb->>'commandId'=e.command_id)\n  OR EXISTS(SELECT 1 FROM command_receipts r WHERE r.command_id=e.command_id AND (CASE WHEN r.result_json IS JSON OBJECT THEN r.result_json::jsonb ELSE '{}'::jsonb END)->>'setId'=s.id)))\n";
// Field-service predicate retired to its native owner
// (modules/field-service/server/src/public/field_outbox.rs QUARANTINE =
// field_outbox_quarantine.sql); keep this verbatim copy in lockstep with that .sql.
const fieldOutbox="(e.event_type LIKE 'field.order.%' OR e.event_type LIKE 'field.agreement.%')\n";
// Operations predicate retired to its native owner
// (modules/operations/server/src/public/field_outbox_quarantine.sql);
// keep this verbatim copy in lockstep with that .sql.
const operationsOutbox="((e.event_type LIKE 'operations.exception.%' AND EXISTS(SELECT 1 FROM operations_exceptions s WHERE s.id=e.aggregate_id AND s.source_kind='field_service_order')) OR (e.event_type LIKE 'operations.policy.%' AND EXISTS(SELECT 1 FROM operations_queue_policies s WHERE s.id=e.aggregate_id AND jsonb_typeof(s.source_kinds_json::jsonb)='array' AND s.source_kinds_json::jsonb<>'[]'::jsonb AND s.source_kinds_json::jsonb <@ '[\"field_service_order\"]'::jsonb)))\n";
// Collaboration predicate retired to its native owner
// (modules/collaboration/server/src/public/field_outbox.rs QUARANTINE =
// field_outbox_quarantine.sql); keep this verbatim copy in lockstep with that .sql.
const collaborationOutbox="(((e.event_type LIKE 'collaboration.action.%' AND EXISTS(SELECT 1 FROM collaboration_action_cards s WHERE s.id=e.aggregate_id AND s.source_type='field_service_order')) OR (e.event_type LIKE 'collaboration.relation.%' AND EXISTS(SELECT 1 FROM collaboration_record_relations s WHERE s.id=e.aggregate_id AND ((s.source_type='field_service_order' AND s.target_type IN ('field_service_order','support_ticket')) OR (s.source_type='support_ticket' AND s.target_type='field_service_order'))))) OR (e.event_type='inbox.delivery.state' AND (EXISTS(SELECT 1 FROM inbox_deliveries d JOIN inbox_events n ON n.id=d.event_id AND n.company_id=d.company_id WHERE d.id=e.aggregate_id AND n.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(n.source_type,n.source_id,n.company_id)) OR EXISTS(SELECT 1 FROM command_receipts r WHERE r.command_id=e.command_id AND (CASE WHEN r.result_json IS JSON OBJECT THEN r.result_json::jsonb ELSE '{}'::jsonb END)->'_nativeFieldInbox'='true'::jsonb))))\n";
// Inventory service-count predicate retired to its native owner
// (modules/inventory/server/src/public/service_count_outbox_quarantine.sql);
// keep this verbatim copy in lockstep with that .sql.
const serviceCountOutboxQuarantine="(\n  (e.aggregate_type='inventory_count' AND e.event_type LIKE 'inventory.count.%'\n   OR e.aggregate_type='flow_assign' AND e.event_type='flow.assign')\n  AND (\n    EXISTS (SELECT 1 FROM inventory_service_initial_physical_sources s WHERE s.count_id=e.aggregate_id)\n    OR EXISTS (SELECT 1 FROM command_receipts r WHERE r.operation='inventory.count.create' AND r.record_id=e.aggregate_id\n      AND (r.result_json IS NULL OR jsonb_typeof(r.result_json::jsonb)<>'object' OR jsonb_exists(r.result_json::jsonb,'_serviceInitialPhysicalStockCount')))\n  )\n  AND NOT (\n    e.aggregate_type='flow_assign'\n    AND (SELECT count(*) FROM flow_events all_events WHERE all_events.command_id=e.command_id)=1\n    AND EXISTS (SELECT 1 FROM flow_events fe JOIN command_receipts fr ON fr.command_id=fe.command_id\n      WHERE fe.command_id=e.command_id AND fe.record_id=e.aggregate_id AND fe.record_version=e.aggregate_version AND e.payload_json::jsonb->>'id'=e.aggregate_id AND e.payload_json::jsonb->'version'=to_jsonb(e.aggregate_version) AND fe.action='assign'\n        AND fe.kind IN ('expense','leave','staff_task','request','transfer','order','invoice','journal','payroll','record')\n        AND fe.company_id=e.payload_json::jsonb->>'companyId' AND fe.actor_user_id=fr.actor_id\n        AND fr.operation='flow.assign' AND fr.record_id=e.aggregate_id\n        AND (CASE WHEN fr.authority_json IS JSON OBJECT THEN fr.authority_json::jsonb ELSE '{}'::jsonb END)->>'companyId'=fe.company_id)\n  )\n)\n";
import { getRuntime, closeRuntime } from "@erpx/platform-runtime-server/adapters/runtime/env";
import { activeSlots, maintenance, runOne, scheduledWork, expenseAiWork, directoryWork, billingWork, pmsWork, posQueueWork, legalWork,attachmentWork } from "@erpx/platform-runtime-server/adapters/runtime/jobs";
import { attachmentRuntimeReadiness } from "@erpx/files-server/public/attachments/readiness";
import { nativeProjectionPredicate } from "../../platform/runtime/server/src/domain/outbox-families";

const nativeBinary=process.env.ERPX_NATIVE_SERVER_BIN,manifest=process.env.ERPX_DATABASE_MANIFEST;
if(!nativeBinary||!manifest)throw new Error("NATIVE_JOBS_CONFIGURATION_REQUIRED");
const env=getRuntime();
// The native jobs supervisor owns every ported outbox family. This launcher
// keeps only the still-TypeScript drains below and must never claim a native
// family through the retained runOne loop.
let stopping=false;
const native: ChildProcess=spawn(nativeBinary,["jobs","--loop","--database-manifest",manifest],{stdio:["ignore","inherit","inherit"],env:process.env});
let nativeFailure=false;
const nativeExit=new Promise<void>(resolve=>{
  native.once("error",error=>{nativeFailure=true;console.error(JSON.stringify({event:"native_jobs_error",code:error.message}));resolve();});
  native.once("exit",(code,signal)=>{if(!stopping){nativeFailure=true;console.error(JSON.stringify({event:"native_jobs_exit",code:code??1,signal}));stopping=true;}resolve();});
});
const stop=()=>{stopping=true;if(native.exitCode===null&&native.signalCode===null)native.kill("SIGTERM");};
// Floating drain promises (e.g. nativeAgentReadPlan inside a drain) can reject
// outside every named pulse/loop catch; without this guard one rejection kills
// the supervisor, stops the heartbeat, and PDA reads jobs as degraded while the
// native loop orphans. Named isolation: warn by name, never abort the sweep.
process.on('unhandledRejection',error=>{console.error(JSON.stringify({event:'jobs_unhandled_rejection',code:error instanceof Error?`${error.name}: ${error.message}`:String(error),stack:error instanceof Error?(error.stack??'').split('\n').slice(0,6):[]}));});
for(const signal of ['SIGINT','SIGTERM'] as const) process.on(signal,stop);
const nativeOutboxQuarantine=`(${serviceCountOutboxQuarantine}) OR (${fieldOutbox}) OR (${operationsOutbox}) OR (${collaborationOutbox}) OR (${filesOutbox}) OR (${financeCustomerOutbox}) OR (${nativeProjectionPredicate})`;
function billingState() {
  const values=env as Record<string,unknown>;
  const owner=typeof values.ERPX_BILLING_DRAIN_OWNER==='string'?values.ERPX_BILLING_DRAIN_OWNER:process.env.ERPX_BILLING_DRAIN_OWNER;
  if(owner===undefined||owner==='typescript')return{owner:'typescript',drain:'typescript',nativeReady:false};
  if(owner!=='rust-sandbox')return{owner:'misconfigured',drain:'misconfigured',nativeReady:false,code:'ERPX_BILLING_DRAIN_OWNER_INVALID'};
  if(process.env.ERPX_NATIVE_BILLING_CONFIG===undefined)return{owner:'rust-sandbox',drain:'unavailable',nativeReady:false,code:'BILLING_NATIVE_EXCLUSIVE_OWNER_REQUIRED'};
  const stripe=typeof values.STRIPE_SECRET_KEY==='string'?values.STRIPE_SECRET_KEY:process.env.STRIPE_SECRET_KEY;
  if(typeof stripe!=='string'||!stripe.startsWith('sk_test_'))return{owner:'rust-sandbox',drain:'unavailable',nativeReady:false,code:'BILLING_SANDBOX_PROVIDER_UNAVAILABLE'};
  return{owner:'rust-sandbox',drain:'delegated',nativeReady:false};
}
let billingStateKey:string|undefined;
async function heartbeat() {
  const attachments=await attachmentRuntimeReadiness();
  const billing=billingState();
  const billingCode=billing.drain==='unavailable'||billing.drain==='misconfigured'?billing.code:undefined;
  const billingKey=`${billing.drain}:${billingCode??''}`;
  await env.CONTROL_DB.prepare(`INSERT INTO runtime_health(service,heartbeat_at,details_json) VALUES('jobs',?,?)
    ON CONFLICT(service) DO UPDATE SET heartbeat_at=excluded.heartbeat_at,details_json=((CASE WHEN jsonb_typeof(runtime_health.details_json::jsonb)='object' THEN runtime_health.details_json::jsonb ELSE '{}'::jsonb END)||(CASE WHEN jsonb_typeof(excluded.details_json::jsonb)='object' THEN excluded.details_json::jsonb ELSE '{}'::jsonb END))::text`)
    .bind(Date.now(),JSON.stringify({maintenance:await maintenance(env.ERPX_DATA_DIR),attachments,billing})).run();
  if(billingCode!==undefined&&billingStateKey!==billingKey)console.warn(JSON.stringify({event:billing.drain==='misconfigured'?'billing_drain_owner_misconfigured':'billing_drain_owner_unavailable',code:billingCode}));
  billingStateKey=billingKey;
}
let legalRunning:Promise<void>|null=null;
const legalPulse=setInterval(()=>{if(stopping||legalRunning)return;legalRunning=(async()=>{if(!await maintenance(env.ERPX_DATA_DIR))await legalWork(env)})().catch(error=>console.error(JSON.stringify({event:'legal_iteration_failed',code:error instanceof Error?error.message:String(error)}))).finally(()=>{legalRunning=null})},5000);
let posRunning: Promise<void> | null = null;
function posPulseWork() {
 if(stopping||posRunning)return;
 posRunning=(async()=>{if(!await maintenance(env.ERPX_DATA_DIR))await posQueueWork(env);})()
  .catch(error=>console.error(JSON.stringify({event:'pos_iteration_failed',code:error instanceof Error?error.message:String(error)}))).finally(()=>{posRunning=null;});
}
const posPulse=setInterval(posPulseWork,3000);
posPulseWork();
let attachmentRunning: Promise<void> | null = null;
function attachmentPulseWork() {
 if(stopping || attachmentRunning)return;
 attachmentRunning=(async()=>{if(!await maintenance(env.ERPX_DATA_DIR))await attachmentWork(env);})()
  .catch(error=>console.error(JSON.stringify({event:'attachment_iteration_failed',code:error instanceof Error?error.message:String(error)}))).finally(()=>{attachmentRunning=null;});
}
const attachmentPulse=setInterval(attachmentPulseWork,2000);
attachmentPulseWork();
// Billing must continue when another module's scheduled work fails.
let billingRunning: Promise<void> | null = null;
function billingPulseWork() {
 if(stopping || billingRunning)return;
 billingRunning=(async()=>{if(await maintenance(env.ERPX_DATA_DIR))return;await billingWork(billingState().drain==='misconfigured'?{...env,ERPX_BILLING_DRAIN_OWNER:'rust-sandbox'}:env);})()
  .catch(error=>console.error(JSON.stringify({event:'billing_iteration_failed',code:error instanceof Error?error.message:String(error),stack:error instanceof Error?(error.stack??'').split('\n').slice(0,5):[]}))).finally(()=>{billingRunning=null;});
}
const billingPulse=setInterval(billingPulseWork,30000);
billingPulseWork();
let pmsRunning: Promise<void> | null = null;
const pmsPulse = setInterval(() => {
 if (stopping || pmsRunning) return;
 pmsRunning=(async()=>{if(!await maintenance(env.ERPX_DATA_DIR))await pmsWork(env);})().catch(error=>console.error(JSON.stringify({event:'pms_iteration_failed',code:error instanceof Error?error.message:String(error)}))).finally(()=>{pmsRunning=null;});
},3000);
let directoryRunning: Promise<void> | null = null;
const directoryPulse = setInterval(() => {
 if(stopping || directoryRunning)return;
 directoryRunning=(async()=>{if(!await maintenance(env.ERPX_DATA_DIR))await directoryWork(env);})()
  .catch(error=>console.error(JSON.stringify({event:'directory_iteration_failed',code:error instanceof Error?error.message:String(error)}))).finally(()=>{directoryRunning=null;});
},10000);
let aiRunning: Promise<void> | null = null;
const aiPulse = setInterval(() => {
  if (stopping || aiRunning) return;
  aiRunning = (async () => { if (!await maintenance(env.ERPX_DATA_DIR)) await expenseAiWork(env); })()
    .catch(error => console.error(JSON.stringify({event:'expense_ai_iteration_failed',code:error instanceof Error?error.message:String(error)})))
    .finally(() => { aiRunning = null; });
}, 3000);
const pulse=setInterval(()=>void heartbeat().catch(error=>console.error(JSON.stringify({event:'jobs_heartbeat_failed',code:error instanceof Error?error.message:String(error)}))),10_000);
try {
  await heartbeat();let scheduledAt=0;
  while(!stopping) {
    try {
      if(!await maintenance(env.ERPX_DATA_DIR)) {
        // The sweep is isolated from the slot loop: a failed sweep warns by
        // name, keeps its 120s cadence, and never starves the claimed jobs.
        if(Date.now()-scheduledAt>=120_000){scheduledAt=Date.now();try{await scheduledWork(env);}catch(error){console.error(JSON.stringify({event:'scheduled_iteration_failed',code:error instanceof Error?error.message:String(error)}));}}
        // Each Holding is isolated: a claim/lease failure on one slot warns
        // by name and never aborts the remaining slots in this iteration.
        for(const slot of await activeSlots(env)){if(stopping)break;try{await runOne(env,slot.id,undefined,nativeOutboxQuarantine);}catch(error){console.error(JSON.stringify({event:'slot_iteration_failed',holdingId:slot.id,code:error instanceof Error?error.message:String(error)}));}}
      }
    } catch(error) {console.error(JSON.stringify({event:'jobs_iteration_failed',code:error instanceof Error?`${error.name}: ${error.message}`:String(error),stack:error instanceof Error?(error.stack??'').split('\n').slice(0,6):[]}));}
    if(!stopping)await new Promise(resolve=>setTimeout(resolve,1000));
  }
} finally {clearInterval(legalPulse);await legalRunning;clearInterval(pmsPulse);await pmsRunning;clearInterval(posPulse);await posRunning;clearInterval(attachmentPulse);await attachmentRunning;clearInterval(billingPulse);await billingRunning;clearInterval(directoryPulse);await directoryRunning;clearInterval(aiPulse);await aiRunning;clearInterval(pulse);stop();await nativeExit;await closeRuntime();}
if(nativeFailure)process.exitCode=1;
