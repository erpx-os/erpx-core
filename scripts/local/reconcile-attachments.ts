import { getRuntime, closeRuntime } from "@erpx/platform-runtime-server/adapters/runtime/env";
import { resourceSlots, registeredResources } from "@erpx/platform-runtime-ui/lib/holding-registry";
import { backfillLegacyAttachments,backfillSpecializedAttachments, reconcileAttachmentStorage } from "@erpx/files-server/public/attachments/migration";
import { buildAttachmentAdjudicationManifest,holdingAttachmentReconciliationReady } from "@erpx/files-server/public/attachments/reconciliation-adjudication";
import { attachmentUploadsFrozen,attachmentsV2Enabled } from "@erpx/files-server/public/attachments/feature";
import { attachmentRuntimeReadiness } from "@erpx/files-server/public/attachments/readiness";
import { drainAttachmentScans } from "@erpx/files-server/public/attachments/service";
import { billingEvidenceReadiness,billingEvidenceReconciliationReady,billingEvidenceStore } from "@erpx/billing-server/public/billing-attachments";
import { nativeDrainBillingEvidenceScans } from "@erpx/billing-server/adapters/billing-attachments";
import { activeHoldingHosts, holdingHostForSlug } from "@erpx/platform-runtime-ui/lib/holding-hosts";
import { holdingBindingsSql } from "../../platform/runtime/server/src/adapters/read-tail-sql";
import { createBillingEvidence, type BillingEvidencePorts, type BillingEvidenceRepository, type ReconciliationInput } from "@erpx/billing-server/application/evidence";
import { nativeBillingOwnerBind, nativeBillingOwnerQuery } from "@erpx/billing-server/adapters/native-billing-owner-write";
import type { BillingEvidenceSource } from "@erpx/billing-server/domain/evidence";
import { detectedAttachmentMediaType } from "@erpx/files-server/public/attachments/preview";
import { scanAttachmentBytes } from "@erpx/files-server/public/attachments/scanner";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import { createHash, randomUUID } from "node:crypto";
import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { runtimeSourceFingerprint } from "./source-fingerprint";

type ReconciliationResult={holdingId:string;scanned:number;backfill:Awaited<ReturnType<typeof backfillLegacyAttachments>>;specialized:Awaited<ReturnType<typeof backfillSpecializedAttachments>>;reconciliation:Awaited<ReturnType<typeof reconcileAttachmentStorage>>};
const apply=process.argv.includes("--apply"),verifyChecksums=process.argv.includes("--checksum"),final=process.argv.includes("--final"),scan=process.argv.includes("--scan"),env=getRuntime(),results:ReconciliationResult[]=[];
// The retired adapter wrapper built these ports from the runtime env;
// keep the same owner kinds and store/scanner wiring for the application call.
function billingEvidencePorts(runtimeEnv: Parameters<typeof billingEvidenceStore>[0]){
  const db=runtimeEnv.CONTROL_DB as PostgresDatabase,store=billingEvidenceStore(runtimeEnv),scannerEnvironment={...process.env,ERPX_ATTACHMENTS_V2:"true"};
  const repository:BillingEvidenceRepository={
    readinessCounts:async()=>(await nativeBillingOwnerQuery(db.pool,"billing_rd_evidence_readiness_counts",[])).rows[0],
    latestFinalReconciliation:async()=>(await nativeBillingOwnerQuery(db.pool,"billing_rd_evidence_latest_final_reconciliation",[])).rows[0],
    sources:async()=>(await nativeBillingOwnerQuery(db.pool,"billing_rd_evidence_sources",[])).rows as BillingEvidenceSource[],
    sourceLedger:async row=>(await nativeBillingOwnerQuery(db.pool,"billing_rd_evidence_source_ledger",[row.id,row.holding_id,row.object_key])).rows[0],
    storedTotals:async()=>(await nativeBillingOwnerQuery(db.pool,"billing_rd_evidence_stored_totals",[])).rows[0],
    pendingScans:async()=>(await nativeBillingOwnerQuery(db.pool,"billing_rd_evidence_pending_scans",[])).rows[0],
    recordReconciliation:({id,input:facts,uploadFrozen,ready,report,pending,now})=>nativeBillingOwnerQuery(db.pool,"reconciliation_run",[id,facts.mode,uploadFrozen,facts.verifyChecksums,facts.scanner.engine,facts.scanner.definitionUpdatedAt,ready,JSON.stringify({scanPending:pending,...report}),now]),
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
function selectedHoldingIds(slots:Array<{id:string}>,argv:string[]){
  const option=argv.find(value=>value.startsWith("--holdings="));
  if(option===undefined)return slots.map(slot=>slot.id);
  const ids=option.slice("--holdings=".length).split(",").map(value=>value.trim()).filter(Boolean);
  if(!ids.length||new Set(ids).size!==ids.length)throw new Error("RECONCILIATION_HOLDINGS_INVALID");
  for(const id of ids)if(!slots.some(slot=>slot.id===id))throw new Error(`RECONCILIATION_HOLDING_UNKNOWN:${id}`);
  return ids;
}
function holdingSlugFor(holdingId:string,filesConfig:string|undefined,registeredSlug:string|undefined){
  let slugs:string[]=[];
  try{
    const parsed=JSON.parse(filesConfig??"") as {holdings?:unknown};
    if(parsed&&typeof parsed==="object"&&Array.isArray(parsed.holdings))slugs=[...new Set(parsed.holdings.flatMap(entry=>entry&&typeof entry==="object"&&"holdingId" in entry&&entry.holdingId===holdingId&&"holdingSlug" in entry&&typeof entry.holdingSlug==="string"&&entry.holdingSlug?entry.holdingSlug:[]))];
  }catch{slugs=[];}
  if(slugs.length>1)throw new Error(`HOLDING_SLUG_AMBIGUOUS:${holdingId}`);
  return slugs[0]??registeredSlug;
}
try{
  const releasePath=join(process.cwd(),'release.json');
  const sourceFingerprint=existsSync(releasePath)
    ?JSON.parse(await readFile(releasePath,'utf8')).sourceFingerprint as string
    :await runtimeSourceFingerprint(process.cwd());
  if(!/^[a-f0-9]{64}$/.test(sourceFingerprint)||process.env.ERPX_ENGINEERING_SOURCE_FINGERPRINT&&process.env.ERPX_ENGINEERING_SOURCE_FINGERPRINT!==sourceFingerprint)throw new Error('RECONCILIATION_SOURCE_IDENTITY_MISMATCH');
  if(final&&attachmentsV2Enabled())throw new Error("FINAL_RECONCILIATION_REQUIRES_GATE_DISABLED");
  if(final&&(!apply||!verifyChecksums||!attachmentUploadsFrozen()))throw new Error("FINAL_RECONCILIATION_REQUIRES_APPLY_CHECKSUM_AND_UPLOAD_FREEZE");
  if(scan&&(!apply||!attachmentUploadsFrozen()))throw new Error("OFFLINE_SCAN_REQUIRES_APPLY_AND_UPLOAD_FREEZE");
  const slots=resourceSlots(env),selectedIds=selectedHoldingIds(slots,process.argv),selectedSlots=slots.filter(slot=>selectedIds.includes(slot.id));
  for(const slot of selectedSlots){
    const {write,files}=registeredResources(env,slot.id),slug=holdingSlugFor(slot.id,process.env.ERPX_NATIVE_FILES_CONFIG,activeHoldingHosts().find(host=>host.holdingId===slot.id)?.holdingSlug);
    if(!slug)throw new Error(`HOLDING_SLUG_UNRESOLVED:${slot.id}`);
    const context={holdingId:slot.id,holdingSlug:slug},scanOptions={offlineMigration:true,holdingId:slot.id,holdingSlug:slug},backfill=await backfillLegacyAttachments(write,{apply},context),specialized=await backfillSpecializedAttachments(write,{apply,files},context);let scanned=0;
    if(scan)while(await drainAttachmentScans(write,files,undefined,scanOptions))scanned++;
    const reconciliation=await reconcileAttachmentStorage(write,files,{verifyChecksums},context);results.push({holdingId:slot.id,scanned,backfill,specialized,reconciliation});
  }
  let billingScanned=0;
  if(scan){
    const bindings=(await env.CONTROL_DB.prepare(holdingBindingsSql('holding_id id,slug'," WHERE status='active' ORDER BY holding_id")).all<{id:string;slug:string}>()).results.filter(binding=>selectedSlots.some(slot=>slot.id===binding.id));
    for(const binding of bindings){
      const registered=holdingHostForSlug(binding.slug); if(!registered) continue;
      let batch=0; do{batch=(await nativeDrainBillingEvidenceScans(new Headers(),registered.holdingSlug,registered.hostname,{limit:250,offlineMigration:true})).processed;billingScanned+=batch;}while(batch>0);
    }
  }
  const runtime=await attachmentRuntimeReadiness(),scanner=runtime.scanner,preview=runtime.preview,freezeConfirmed=!final||attachmentUploadsFrozen();
  const billingReconciliation=final
    ?await recordBillingEvidenceReconciliation(env,{mode:"final",verifyChecksums,scanner:{ready:scanner.ready,enabled:scanner.enabled,engine:scanner.engine,definitionUpdatedAt:scanner.definitionUpdatedAt}})
    :{id:null,ready:false,uploadFrozen:attachmentUploadsFrozen(),checksumsVerified:verifyChecksums,report:await reconcileBillingEvidenceStorage(env,{verifyChecksums})};
  if(!final)billingReconciliation.ready=billingEvidenceReconciliationReady(billingReconciliation.report);
  const billing=await billingEvidenceReadiness(env);
  const prerequisites=freezeConfirmed&&scanner.ready&&scanner.enabled&&preview.ready&&billing.ready;
  const gateReady=final&&prerequisites&&billingReconciliation.ready&&results.every(holdingAttachmentReconciliationReady);
  const snapshot={sourceFingerprint,reconciledAt:Date.now(),apply,verifyChecksums,final,scan,freezeConfirmed,scanner,preview,billing,billingReconciliation,billingScanned,gateReady,results};
  const adjudication=buildAttachmentAdjudicationManifest(snapshot);
  if(final)for(const result of results){const {write}=registeredResources(env,result.holdingId);await write.prepare(`INSERT INTO attachment_reconciliation_runs(id,mode,upload_frozen,checksums_verified,scanner_engine,scanner_definition_at,ready,report_json,created_at)
    VALUES(?,'final',true,true,?,?,?,?,?)`).bind(`attachment-reconciliation-${randomUUID()}`,scanner.engine,scanner.definitionUpdatedAt,prerequisites&&billingReconciliation.ready&&holdingAttachmentReconciliationReady(result),JSON.stringify({sourceFingerprint,scanned:result.scanned,backfill:result.backfill,specialized:result.specialized,reconciliation:result.reconciliation,billing,billingReconciliation,billingScanned,scanner,preview,adjudication}),Date.now()).run();}
  process.stdout.write(`${JSON.stringify({...snapshot,adjudication},null,2)}\n`);
}finally{await closeRuntime();}
