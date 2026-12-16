/** Real provider boundary rehearsal; no synthetic webhook/provider success. */
import {readFile,writeFile,mkdir} from 'node:fs/promises';
import {dirname,join,resolve} from 'node:path';
import {spawn} from 'node:child_process';
import {mock} from 'bun:test';
import {assertHospitalityDevelopmentTarget} from "@erpx/platform-shared-ui/lib/hospitality-seed-target";
import {posDemoCompany as company} from "../../../fixtures/pos/catalog";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {PostgresDatabase} from "@erpx/platform-runtime-server/adapters/runtime/postgres";
mock.module('next/navigation',()=>({forbidden:()=>{throw new Error('CLI_PAGE_FORBIDDEN');},redirect:()=>{throw new Error('CLI_REDIRECT_FORBIDDEN');}}));
const path=process.env.ERPX_DATABASE_MANIFEST;if(!path)throw new Error('DEVELOPMENT_MANIFEST_REQUIRED');
const app=JSON.parse(await readFile(path,'utf8')),jobsPath=join(dirname(path),'databases-jobs.json'),jobs=JSON.parse(await readFile(jobsPath,'utf8'));
assertHospitalityDevelopmentTarget(app,process.env.ERPX_ENVIRONMENT);assertHospitalityDevelopmentTarget(jobs,process.env.ERPX_ENVIRONMENT);
if(!process.env.POS_STRIPE_TEST_SECRET_KEY?.startsWith('sk_test_'))throw new Error('STRIPE_TEST_KEYS_REQUIRED');
process.env.ERPX_DATABASE_MANIFEST=jobsPath;process.env.ERPX_PROCESS_ROLE='jobs';
const {closeRuntime}=await import("@erpx/platform-runtime-server/adapters/runtime/env");
const {posCommand}=await import("@erpx/pos-server/public/pos-core");
const {one,all}=await import("@erpx/platform-runtime-server/public/runtime/sql");
const {drainPos,stripeCall}=await import("@erpx/pos-server/public/pos-stripe");
const db=new PostgresDatabase({connectionString:jobs.databases.H001_DB,max:2});
const actor={userId:'pos-thb-v1-admin',assignmentId:'pos-thb-v1-admin-access',role:'holding_owner',companyId:company,branchId:null,departmentId:null,holdingId:'h001',holdingSlug:'acme',holdingName:'ACME',name:'POS demo administrator',email:'admin@pos-thb-v1.example',assignmentScope:'holding',inherited:false,modules:['pos','finance'],assignments:[],workspaces:[],scope:{kind:'holding',holdingId:'h001',holdingSlug:'acme',holdingName:'ACME',companyId:company}} as WorkContext;
const directory=resolve('.scratch/dev/pos-stripe-sandbox');await mkdir(directory,{recursive:true,mode:0o700});
try{
 const platform=await stripeCall(false,'account');
 // v1 reached Stripe before Connect activation and Stripe cached its rejection.
 // This distinct attempt is safe only after verifying that it created no account.
 const refreshKey=process.argv.find(arg=>arg.startsWith('--refresh-key='))?.slice('--refresh-key='.length);
 const result=await posCommand(db,actor,refreshKey?'connection.refresh':'connection.create',{livemode:false},refreshKey??'pos-sandbox-real-connect-after-activation-v2');
 const previous=await one(db,'SELECT id,state,last_error FROM pos_jobs WHERE record_id=? AND company_id=?',result.id,company);
 if(previous?.state==='exception'&&['STRIPE_HTTP_401','STRIPE_HTTP_400'].includes(String(previous.last_error)))await posCommand(db,actor,'exception.retry',{id:previous.id,accountingDate:new Intl.DateTimeFormat('en-CA',{timeZone:'Asia/Bangkok'}).format(new Date()),reason:'Stripe key verified and Connect platform setup confirmed'},`pos-sandbox-connect-configured-v2:${previous.id}`);
 const nativeWorker=process.argv.includes('--native-worker');
 if(nativeWorker){
  // Native realm mode: provider jobs are stripe_native_* in pos_jobs and are
  // claimed only by the Rust provider worker loop
  // (pos-stripe-worker --development-config <config>); the --once
  // --database-manifest form is the complete_sale drain and never claims
  // provider jobs. The TS connection producer enqueues legacy
  // connect/connect_refresh kinds, so a native realm also requires the
  // native command producer; fail closed instead of draining the wrong queue.
  const binary=process.env.ERPX_NATIVE_SERVER_BIN,devConfig=process.env.ERPX_POS_STRIPE_DEV_CONFIG;
  if(!binary||!devConfig)throw new Error('NATIVE_POS_STRIPE_WORKER_REQUIRED');
  const produced=await one(db,'SELECT kind FROM pos_jobs WHERE record_id=? AND company_id=?',result.id,company);
  if(!produced||!String(produced.kind).startsWith('stripe_native_'))throw new Error(`NATIVE_POS_STRIPE_PRODUCER_REQUIRED:${produced?.kind??'missing'}`);
  const child=spawn(binary,['pos-stripe-worker','--development-config',devConfig],{env:process.env,stdio:'inherit',windowsHide:true});
  const exited=new Promise(done=>{child.once('exit',done);child.once('error',done);});
  try{
   const deadline=Date.now()+120000;let settled=false;
   while(Date.now()<deadline&&!settled){
    const state=await one(db,'SELECT state FROM pos_jobs WHERE record_id=? AND company_id=?',result.id,company);
    settled=state?.state==='completed'||state?.state==='exception';
    if(!settled)await new Promise(done=>setTimeout(done,1000));
   }
   if(!settled)throw new Error('NATIVE_POS_STRIPE_WORKER_TIMEOUT');
  }finally{child.kill('SIGTERM');await exited;}
 }else if(!process.argv.includes('--worker-only'))await drainPos(db,'h001',4,company);
 const job=await one(db,'SELECT state,last_error,payload_json FROM pos_jobs WHERE record_id=? AND company_id=?',result.id,company);
 const connection=await one(db,'SELECT account_id,livemode,state,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,requirements_json,thb_bank_ready,payout_interval,native_profile_json IS NOT NULL AS native_profile_present FROM pos_connections WHERE company_id=?',company);
 const jobsStatus=await all(db,'SELECT kind,state,last_error FROM pos_jobs WHERE company_id=?',company);
 const events=await all(db,'SELECT id,event_type,applied_at FROM pos_stripe_events WHERE company_id=? ORDER BY received_at DESC LIMIT 20',company);
 // Legacy TS events own one `event` job; native webhook events are applied
 // at accept time and own one derived stripe_native_refresh job instead.
 const eventSources=await all(db,"SELECT e.id,e.event_type,e.applied_at,COUNT(j.id)::int job_count,COUNT(j.id) FILTER (WHERE j.state='completed')::int completed_jobs FROM pos_stripe_events e LEFT JOIN pos_jobs j ON j.company_id=e.company_id AND ((j.kind='event' AND j.record_id=e.id) OR (j.kind='stripe_native_refresh' AND j.record_id='event:'||e.id)) WHERE e.company_id=? GROUP BY e.id,e.event_type,e.applied_at ORDER BY e.id",company);
 if(eventSources.some(event=>event.job_count!==1))throw new Error('DUPLICATE_OR_MISSING_PROVIDER_EVENT_JOB');
 let provider:Record<string,unknown>|null=null;
 if(connection){if(connection.livemode)throw new Error('LIVE_PROVIDER_FORBIDDEN');const account=await stripeCall(false,`accounts/${connection.account_id}`);provider={id:account.id,country:account.country,charges_enabled:account.charges_enabled,payouts_enabled:account.payouts_enabled,capabilities:account.capabilities,controller:account.controller,requirements:account.requirements};}
 const payload=JSON.parse(String(job?.payload_json??'{}'));
 const proof={schema:1,realStripeApi:true,syntheticWebhook:false,nativeWorker,company,checkedAt:new Date().toISOString(),platformAccount:platform.id,connection,provider,jobs:jobsStatus,events,eventSources,onboardingUrl:payload.url??null,acceptance:{hostedOnboarding:connection?.state==='ready'?'passed':'awaiting merchant onboarding',accountWebhook:events.some(event=>event.event_type==='account.updated'&&event.applied_at)?(nativeWorker?'verified provider delivery processed by native webhook/refresh worker':'verified provider delivery processed by worker'):'not received',card:'not run',promptpay:'not run',refund:'not run',webhookReplay:'payment/refund not run; account-event source counts recorded separately',recovery:'not run'}};
 await writeFile(join(directory,'verification.json'),JSON.stringify(proof,null,2),{mode:0o600});
 console.log(JSON.stringify({...proof,onboardingUrl:proof.onboardingUrl?'saved in private verification file':null},null,2));
 if(!connection||connection.state!=='ready')process.exitCode=2;
}finally{await db.close();await closeRuntime();}
