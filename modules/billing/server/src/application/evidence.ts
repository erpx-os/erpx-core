import {billingEvidenceReconciliationReady,type BillingEvidenceSource,type BillingEvidenceReconciliation} from '@erpx/billing-server/domain/evidence';
export interface BillingEvidenceRepository {
 readinessCounts():Promise<{pending:string|number;sealed_malware:string|number}>;
 latestFinalReconciliation():Promise<{ready:boolean;created_at:number}|undefined>;
 sources():Promise<BillingEvidenceSource[]>;
 sourceLedger(source:BillingEvidenceSource):Promise<{bytes:number}|undefined>;
 storedTotals():Promise<{stored_bytes:string|number;duplicate_objects:string|number}>;
 pendingScans():Promise<{pending:string|number}>;
 recordReconciliation(facts:{id:string;input:ReconciliationInput;uploadFrozen:boolean;ready:boolean;report:BillingEvidenceReconciliation;pending:number;now:number}):Promise<unknown>;
}
export type ReconciliationInput={mode:'audit'|'final';verifyChecksums:boolean;scanner:{ready:boolean;enabled:boolean;engine:string|null;definitionUpdatedAt:number|null}};
export interface BillingEvidencePorts {
 repository:BillingEvidenceRepository;uploadsFrozen():boolean;now():number;id():string;
 objectHead(key:string):Promise<{size:number}|null>;objectBytes(key:string):Promise<Uint8Array|null>;
 listObjects(cursor:string|undefined):Promise<{objects:{key:string}[];truncated:boolean;cursor?:string}>;
 hash(bytes:Uint8Array):string;
}
export function createBillingEvidence(ports:BillingEvidencePorts){const repo=ports.repository;
 async function billingEvidenceReadiness(){const row=await repo.readinessCounts(),latest=await repo.latestFinalReconciliation(),scanReady=Number(row.pending)===0,reconciliationReady=latest?.ready===true;return {ready:scanReady&&reconciliationReady,scanReady,reconciliationReady,pending:Number(row.pending),sealedMalware:Number(row.sealed_malware),reconciledAt:latest?Number(latest.created_at):null};}
 async function reconcileBillingEvidenceStorage({verifyChecksums=false}:{verifyChecksums?:boolean}={}){const rows=await repo.sources(),report:BillingEvidenceReconciliation={sources:rows.length,unavailable:0,sealedMalware:0,destroyed:0,missingObjects:[],sizeMismatches:[],checksumMismatches:[],missingLedger:[],orphanObjects:[],ledgerStoredBytes:0,physicalStoredBytes:0,quotaDeltaBytes:0,duplicateLedgerObjects:0},known=new Set<string>();
  for(const row of rows){if(['legacy_unscanned','quarantined','scanning','scan_error'].includes(row.source_state))report.unavailable++;if(row.source_state==='malware_rejected')report.sealedMalware++;if(row.source_state==='destroyed'){report.destroyed++;continue;}known.add(row.object_key);const head=await ports.objectHead(row.object_key);if(!head){report.missingObjects.push(row.id);continue;}report.physicalStoredBytes+=head.size;if(head.size!==Number(row.size))report.sizeMismatches.push(row.id);if(verifyChecksums){const bytes=await ports.objectBytes(row.object_key);if(!bytes||ports.hash(bytes)!==row.sha256)report.checksumMismatches.push(row.id);}const ledger=await repo.sourceLedger(row);if(!ledger||Number(ledger.bytes)!==Number(row.size))report.missingLedger.push(row.id);}
  const totals=await repo.storedTotals();report.ledgerStoredBytes=Number(totals.stored_bytes);report.quotaDeltaBytes=report.ledgerStoredBytes-report.physicalStoredBytes;report.duplicateLedgerObjects=Number(totals.duplicate_objects);let cursor:string|undefined;do{const page=await ports.listObjects(cursor);for(const object of page.objects)if(!known.has(object.key))report.orphanObjects.push(object.key);cursor=page.truncated?page.cursor:undefined;}while(cursor);return report;
 }
 async function recordBillingEvidenceReconciliation(input:ReconciliationInput){const uploadFrozen=ports.uploadsFrozen();if(input.mode==='final'&&(!uploadFrozen||!input.verifyChecksums))throw new Error('FINAL_BILLING_RECONCILIATION_REQUIRES_CHECKSUM_AND_UPLOAD_FREEZE');const report=await reconcileBillingEvidenceStorage({verifyChecksums:input.verifyChecksums}),scan=await repo.pendingScans(),ready=Number(scan.pending)===0&&billingEvidenceReconciliationReady(report)&&input.scanner.ready&&input.scanner.enabled&&(input.mode!=='final'||uploadFrozen&&input.verifyChecksums),now=ports.now(),id=`billing-reconciliation-${ports.id()}`;await repo.recordReconciliation({id,input,uploadFrozen,ready,report,pending:Number(scan.pending),now});return {id,ready,uploadFrozen,checksumsVerified:input.verifyChecksums,report};}
 return {billingEvidenceReadiness,reconcileBillingEvidenceStorage,recordBillingEvidenceReconciliation};
}
