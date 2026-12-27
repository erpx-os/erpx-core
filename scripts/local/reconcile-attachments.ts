import { getRuntime, closeRuntime } from "@erpx/platform-runtime-server/adapters/runtime/env";
import { resourceSlots, registeredResources } from "@erpx/platform-runtime-ui/lib/holding-registry";
import { backfillLegacyAttachments,backfillSpecializedAttachments, reconcileAttachmentStorage } from "@erpx/files-server/public/attachments/migration";
import { buildAttachmentAdjudicationManifest,holdingAttachmentReconciliationReady } from "@erpx/files-server/public/attachments/reconciliation-adjudication";
import { attachmentUploadsFrozen,attachmentsV2Enabled } from "@erpx/files-server/public/attachments/feature";
import { attachmentRuntimeReadiness } from "@erpx/files-server/public/attachments/readiness";
import { drainAttachmentScans } from "@erpx/files-server/public/attachments/service";
import { billingEvidenceReadiness,billingEvidenceReconciliationReady,billingEvidenceStore } from "@erpx/billing-server/public/billing-attachments";
import { billingEvidenceSources, nativeDrainBillingEvidenceScans } from "@erpx/billing-server/adapters/billing-attachments";
import { activeHoldingHosts, holdingHostForSlug } from "@erpx/platform-runtime-ui/lib/holding-hosts";
import { holdingBindingsSql } from "../../platform/runtime/server/src/adapters/read-tail-sql";
import { createBillingEvidence, type BillingEvidencePorts, type BillingEvidenceRepository, type ReconciliationInput } from "@erpx/billing-server/application/evidence";
import { nativeBillingOwnerBind, nativeBillingOwnerExecutedQuery } from "@erpx/billing-server/adapters/native-billing-owner-write";
import { detectedAttachmentMediaType } from "@erpx/files-server/public/attachments/preview";
import { scanAttachmentBytes } from "@erpx/files-server/public/attachments/scanner";
import { createHash, randomUUID } from "node:crypto";
import { existsSync, writeSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { runtimeSourceFingerprint } from "./source-fingerprint";
import { selectedHoldingIds } from "./reconcile-holdings-selector";

type ReconciliationResult={holdingId:string;scanned:number;backfill:Awaited<ReturnType<typeof backfillLegacyAttachments>>;specialized:Awaited<ReturnType<typeof backfillSpecializedAttachments>>;reconciliation:Awaited<ReturnType<typeof reconcileAttachmentStorage>>};
const apply=process.argv.includes("--apply"),verifyChecksums=process.argv.includes("--checksum"),final=process.argv.includes("--final"),scan=process.argv.includes("--scan"),env=getRuntime(),results:ReconciliationResult[]=[];
// The retired adapter wrapper built these ports from the runtime env;
// keep the same owner kinds and store/scanner wiring for the application call.
const reconcileStages=['source-identity','gate','scope','files-backfill','files-scan','files-reconcile','billing-bindings','billing-config','billing-drain','runtime-readiness','billing-reconcile','billing-readiness','adjudication','final-insert','receipt'] as const;
const reconcileCodes=['RECONCILIATION_SOURCE_IDENTITY_MISMATCH','FINAL_RECONCILIATION_REQUIRES_GATE_DISABLED','FINAL_RECONCILIATION_REQUIRES_APPLY_CHECKSUM_AND_UPLOAD_FREEZE','OFFLINE_SCAN_REQUIRES_APPLY_AND_UPLOAD_FREEZE','HOLDING_SLUG_AMBIGUOUS','HOLDING_SLUG_UNRESOLVED','BILLING_DRAIN_CONFIG_MALFORMED','BILLING_DRAIN_TARGET_MISMATCH','BILLING_DRAIN_TARGET_UNRESOLVED','BILLING_DRAIN_UNAVAILABLE','BILLING_DRAIN_CONFIGURATION_INVALID','BILLING_DRAIN_REQUEST_INVALID','BILLING_DRAIN_RESPONSE_INVALID','BILLING_DRAIN_OWNER_REJECTED','BILLING_DRAIN_UNKNOWN_FAILURE','RECONCILE_UNKNOWN_FAILURE'] as const;
type ReconcileStage=typeof reconcileStages[number];
type ReconcileCode=typeof reconcileCodes[number];
function safeReconcileCode(error:unknown):ReconcileCode{
  const message=error instanceof Error?error.message:'';
  for(const code of reconcileCodes){if(code==='RECONCILE_UNKNOWN_FAILURE')continue;if(message===code||message.startsWith(`${code}:`))return code;}
  return 'RECONCILE_UNKNOWN_FAILURE';
}
function emitReconcileFailure(stage:ReconcileStage,error:unknown){
  try{writeSync(2,`${JSON.stringify({event:'attachment_reconcile_failed',schemaVersion:1,stage,code:safeReconcileCode(error)})}\n`);}catch{}
}
function drainFailureCode(error:unknown):ReconcileCode{
  const record=error&&typeof error==='object'?error as {code?:unknown;status?:unknown}:undefined;
  const code=typeof record?.code==='string'?record.code:'';
  if(code==='NATIVE_BILLING_EVIDENCE_UNAVAILABLE')return 'BILLING_DRAIN_UNAVAILABLE';
  if(code==='NATIVE_BILLING_EVIDENCE_CONFIGURATION_INVALID')return 'BILLING_DRAIN_CONFIGURATION_INVALID';
  if(code==='NATIVE_BILLING_EVIDENCE_REQUEST_INVALID')return 'BILLING_DRAIN_REQUEST_INVALID';
  if(code==='NATIVE_BILLING_EVIDENCE_RESPONSE_INVALID')return 'BILLING_DRAIN_RESPONSE_INVALID';
  if(code==='NATIVE_BILLING_EVIDENCE_FAILED')return 'BILLING_DRAIN_OWNER_REJECTED';
  const status=typeof record?.status==='number'&&Number.isSafeInteger(record.status)?record.status:0;
  if(status>=400&&status<500)return 'BILLING_DRAIN_OWNER_REJECTED';
  if(status>=500&&status<600)return 'BILLING_DRAIN_UNAVAILABLE';
  return 'BILLING_DRAIN_UNKNOWN_FAILURE';
}
function billingEvidencePorts(runtimeEnv: Parameters<typeof billingEvidenceStore>[0]){
  const store=billingEvidenceStore(runtimeEnv),scannerEnvironment={...process.env,ERPX_ATTACHMENTS_V2:"true"};
  const repository:BillingEvidenceRepository={
    readinessCounts:async()=>(await nativeBillingOwnerExecutedQuery("billing_rd_evidence_readiness_counts",[])).rows[0],
    latestFinalReconciliation:async()=>(await nativeBillingOwnerExecutedQuery("billing_rd_evidence_latest_final_reconciliation",[])).rows[0],
    sources:async()=>billingEvidenceSources(),
    sourceLedger:async row=>(await nativeBillingOwnerExecutedQuery("billing_rd_evidence_source_ledger",[row.id,row.holding_id,row.object_key])).rows[0],
    storedTotals:async()=>(await nativeBillingOwnerExecutedQuery("billing_rd_evidence_stored_totals",[])).rows[0],
    pendingScans:async()=>(await nativeBillingOwnerExecutedQuery("billing_rd_evidence_pending_scans",[])).rows[0],
    recordReconciliation:({id,input:facts,uploadFrozen,ready,report,pending,now})=>nativeBillingOwnerExecutedQuery("reconciliation_run",[id,facts.mode,uploadFrozen,facts.verifyChecksums,facts.scanner.engine,facts.scanner.definitionUpdatedAt,ready,JSON.stringify({scanPending:pending,...report}),now]),
  };
  const ports:BillingEvidencePorts={
    repository,
    uploadsFrozen:attachmentUploadsFrozen,
    now:Date.now,
    id:randomUUID,
    objectHead:key=>store.head(key),
    objectBytes:async key=>{const object=await store.get(key);return object?new Uint8Array(await object.arrayBuffer()):null;},
    listObjects:cursor=>store.list({cursor,limit:1000}),
    hash:bytes=>createHash("sha256").update(bytes).digest("hex"),
  };
  return ports;
}
function recordBillingEvidenceReconciliation(runtimeEnv: Parameters<typeof billingEvidenceStore>[0],input:ReconciliationInput){return createBillingEvidence(billingEvidencePorts(runtimeEnv)).recordBillingEvidenceReconciliation(input);}
function reconcileBillingEvidenceStorage(runtimeEnv: Parameters<typeof billingEvidenceStore>[0],options:{verifyChecksums?:boolean}={}){return createBillingEvidence(billingEvidencePorts(runtimeEnv)).reconcileBillingEvidenceStorage(options);}
function holdingSlugFor(holdingId:string,filesConfig:string|undefined,registeredSlug:string|undefined){
  let slugs:string[]=[];
  try{
    const parsed=JSON.parse(filesConfig??"") as {holdings?:unknown};
    if(parsed&&typeof parsed==="object"&&Array.isArray(parsed.holdings))slugs=[...new Set(parsed.holdings.flatMap(entry=>entry&&typeof entry==="object"&&"holdingId" in entry&&entry.holdingId===holdingId&&"holdingSlug" in entry&&typeof entry.holdingSlug==="string"&&entry.holdingSlug?entry.holdingSlug:[]))];
  }catch{slugs=[];}
  if(slugs.length>1)throw new Error(`HOLDING_SLUG_AMBIGUOUS:${holdingId}`);
  return slugs[0]??registeredSlug;
}
let reconcileStage:ReconcileStage='source-identity';
try{
 try{
  const releasePath=join(process.cwd(),'release.json');
  const sourceFingerprint=existsSync(releasePath)
    ?JSON.parse(await readFile(releasePath,'utf8')).sourceFingerprint as string
    :await runtimeSourceFingerprint(process.cwd());
  if(!/^[a-f0-9]{64}$/.test(sourceFingerprint)||process.env.ERPX_ENGINEERING_SOURCE_FINGERPRINT&&process.env.ERPX_ENGINEERING_SOURCE_FINGERPRINT!==sourceFingerprint)throw new Error('RECONCILIATION_SOURCE_IDENTITY_MISMATCH');
  reconcileStage='gate';
  if(final&&attachmentsV2Enabled())throw new Error("FINAL_RECONCILIATION_REQUIRES_GATE_DISABLED");
  if(final&&(!apply||!verifyChecksums||!attachmentUploadsFrozen()))throw new Error("FINAL_RECONCILIATION_REQUIRES_APPLY_CHECKSUM_AND_UPLOAD_FREEZE");
  if(scan&&(!apply||!attachmentUploadsFrozen()))throw new Error("OFFLINE_SCAN_REQUIRES_APPLY_AND_UPLOAD_FREEZE");
  reconcileStage='scope';
  const slots=resourceSlots(env),selectedIds=selectedHoldingIds(slots,process.argv.slice(2)),selectedSlots=slots.filter(slot=>selectedIds.includes(slot.id));
  for(const slot of selectedSlots){
    reconcileStage='scope';
    const {write,files}=registeredResources(env,slot.id),slug=holdingSlugFor(slot.id,process.env.ERPX_NATIVE_FILES_CONFIG,activeHoldingHosts().find(host=>host.holdingId===slot.id)?.holdingSlug);
    if(!slug)throw new Error(`HOLDING_SLUG_UNRESOLVED:${slot.id}`);
    reconcileStage='files-backfill';
    const context={holdingId:slot.id,holdingSlug:slug},scanOptions={offlineMigration:true,holdingId:slot.id,holdingSlug:slug},backfill=await backfillLegacyAttachments(write,{apply},context),specialized=await backfillSpecializedAttachments(write,{apply,files},context);let scanned=0;
    if(scan){reconcileStage='files-scan';while(await drainAttachmentScans(write,files,undefined,scanOptions))scanned++;}
    reconcileStage='files-reconcile';
    const reconciliation=await reconcileAttachmentStorage(write,files,{verifyChecksums},context);results.push({holdingId:slot.id,scanned,backfill,specialized,reconciliation});
  }
  let billingScanned=0;const billingDrained:Record<string,number>={},billingSkippedInternal:string[]=[];
  if(scan){
    reconcileStage='billing-bindings';
    const bindings=(await env.CONTROL_DB.prepare(holdingBindingsSql('holding_id id,slug'," WHERE status='active' ORDER BY holding_id")).all<{id:string;slug:string}>()).results.filter(binding=>selectedSlots.some(slot=>slot.id===binding.id));
    reconcileStage='billing-config';
    const cohortTrios=new Map<string,{holdingSlug:string;host:string}>();
    for(const raw of [process.env.ERPX_NATIVE_BILLING_CONFIG,process.env.ERPX_NATIVE_FILES_CONFIG]){
      if(!raw)continue;
      let parsed:{holdings?:unknown};
      try{parsed=JSON.parse(raw) as {holdings?:unknown};}catch{throw new Error('BILLING_DRAIN_CONFIG_MALFORMED');}
      if(!parsed||typeof parsed!=='object'||(parsed.holdings!==undefined&&!Array.isArray(parsed.holdings)))throw new Error('BILLING_DRAIN_CONFIG_MALFORMED');
      for(const h of (parsed.holdings??[]) as Array<Record<string,unknown>>){
        if(!h||typeof h!=='object')throw new Error('BILLING_DRAIN_CONFIG_MALFORMED');
        if(typeof h.holdingId!=='string'||!h.holdingId||typeof h.holdingSlug!=='string'||!h.holdingSlug||((typeof h.host!=='string'||!h.host)&&(typeof h.origin!=='string'||!h.origin)))continue;
        let host:string;
        try{host=typeof h.host==='string'&&h.host?h.host:new URL(h.origin as string).host;}catch{throw new Error(`BILLING_DRAIN_CONFIG_MALFORMED:${h.holdingId}`);}
        const prior=cohortTrios.get(h.holdingId);
        if(prior&&(prior.holdingSlug!==h.holdingSlug||prior.host!==host))throw new Error(`HOLDING_SLUG_AMBIGUOUS:${h.holdingId}`);
        if(!prior)cohortTrios.set(h.holdingId,{holdingSlug:h.holdingSlug,host});
      }
    }
    reconcileStage='billing-drain';
    for(const binding of bindings){
      if(binding.id==='h003'){billingSkippedInternal.push(binding.id);continue;}
      const trio=cohortTrios.get(binding.id);
      if(trio&&trio.holdingSlug!==binding.slug)throw new Error(`BILLING_DRAIN_TARGET_MISMATCH:${binding.id}`);
      const registered=trio?undefined:holdingHostForSlug(binding.slug);
      if(!trio&&!registered)throw new Error(`BILLING_DRAIN_TARGET_UNRESOLVED:${binding.id}`);
      if(!trio&&registered!.holdingId!==binding.id)throw new Error(`BILLING_DRAIN_TARGET_MISMATCH:${binding.id}`);
      const slug=trio?trio.holdingSlug:registered!.holdingSlug,host=trio?trio.host:registered!.hostname;
      let batch=0,drained=0; do{try{batch=(await nativeDrainBillingEvidenceScans(new Headers(),slug,host,{limit:100,offlineMigration:true})).processed;}catch(error){throw new Error(drainFailureCode(error));}billingScanned+=batch;drained+=batch;}while(batch>0);
      billingDrained[binding.id]=(billingDrained[binding.id]??0)+drained;
    }
  }
  reconcileStage='runtime-readiness';
  const runtime=await attachmentRuntimeReadiness(),scanner=runtime.scanner,preview=runtime.preview,freezeConfirmed=!final||attachmentUploadsFrozen();
  reconcileStage='billing-reconcile';
  const billingReconciliation=final
    ?await recordBillingEvidenceReconciliation(env,{mode:"final",verifyChecksums,scanner:{ready:scanner.ready,enabled:scanner.enabled,engine:scanner.engine,definitionUpdatedAt:scanner.definitionUpdatedAt}})
    :{id:null,ready:false,uploadFrozen:attachmentUploadsFrozen(),checksumsVerified:verifyChecksums,report:await reconcileBillingEvidenceStorage(env,{verifyChecksums})};
  if(!final)billingReconciliation.ready=billingEvidenceReconciliationReady(billingReconciliation.report);
  reconcileStage='billing-readiness';
  const billing=await billingEvidenceReadiness(env);
  const prerequisites=freezeConfirmed&&scanner.ready&&scanner.enabled&&preview.ready&&billing.ready;
  const gateReady=final&&prerequisites&&billingReconciliation.ready&&results.every(holdingAttachmentReconciliationReady);
  reconcileStage='adjudication';
  const snapshot={sourceFingerprint,reconciledAt:Date.now(),apply,verifyChecksums,final,scan,freezeConfirmed,scanner,preview,billing,billingReconciliation,billingScanned,billingDrained,billingSkippedInternal,gateReady,results};
  const adjudication=buildAttachmentAdjudicationManifest(snapshot);
  reconcileStage='final-insert';
  if(final)for(const result of results){const {write}=registeredResources(env,result.holdingId);await write.prepare(`INSERT INTO attachment_reconciliation_runs(id,mode,upload_frozen,checksums_verified,scanner_engine,scanner_definition_at,ready,report_json,created_at)
    VALUES(?,'final',true,true,?,?,?,?,?)`).bind(`attachment-reconciliation-${randomUUID()}`,scanner.engine,scanner.definitionUpdatedAt,prerequisites&&billingReconciliation.ready&&holdingAttachmentReconciliationReady(result),JSON.stringify({sourceFingerprint,scanned:result.scanned,backfill:result.backfill,specialized:result.specialized,reconciliation:result.reconciliation,billing,billingReconciliation,billingScanned,billingDrained,billingSkippedInternal,scanner,preview,adjudication}),Date.now()).run();}
  reconcileStage='receipt';
  process.stdout.write(`${JSON.stringify({...snapshot,adjudication},null,2)}\n`);
 }catch(error){emitReconcileFailure(reconcileStage,error);throw error;}
}finally{await closeRuntime();}
