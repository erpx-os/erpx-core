import "server-only";

import { createHash,randomUUID } from "node:crypto";
import { join } from "node:path";
import type { RuntimeEnv } from "@erpx/platform-runtime-server/public/runtime/env";
import type { FileStore } from "@erpx/platform-runtime-server/public/runtime/types";
import { LocalFileStore } from "@erpx/platform-runtime-server/public/runtime/filesystem";
import { MinioFileStore } from "@erpx/platform-runtime-server/public/runtime/minio";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { attachmentUploadsFrozen } from "@erpx/files-server/public/attachments/feature";

export function billingEvidenceStore(env: RuntimeEnv): FileStore {
  const local = new LocalFileStore(join(env.ERPX_DATA_DIR, "files", "platform-billing"));
  return process.env.ERPX_MINIO_ENDPOINT && process.env.ERPX_MINIO_BUCKET
    ? new MinioFileStore(process.env.ERPX_MINIO_BUCKET, `environments/${env.ERPX_ENVIRONMENT}/platform-billing`, process.env.ERPX_MINIO_ENDPOINT, process.env.ERPX_MINIO_ACCESS_KEY ?? "", process.env.ERPX_MINIO_SECRET_KEY ?? "", process.env.ERPX_MINIO_REGION ?? "us-east-1", undefined, local)
    : local;
}

import {createBillingEvidence,type BillingEvidenceRepository} from '@erpx/billing-server/application/evidence';
import {nativeBillingOwnerExecutedQuery} from '@erpx/billing-server/adapters/native-billing-owner-write';
import type {BillingEvidenceSource} from '@erpx/billing-server/domain/evidence';
export {billingEvidenceReconciliationReady} from '@erpx/billing-server/domain/evidence';
function nativeEvidence(env:RuntimeEnv){const store=billingEvidenceStore(env);const repository:BillingEvidenceRepository={
readinessCounts:async()=>(await nativeBillingOwnerExecutedQuery('billing_rd_evidence_readiness_counts',[])).rows[0],
latestFinalReconciliation:async()=>(await nativeBillingOwnerExecutedQuery('billing_rd_evidence_latest_final_reconciliation',[])).rows[0],
sources:async()=>billingEvidenceSources(),
sourceLedger:async row=>(await nativeBillingOwnerExecutedQuery('billing_rd_evidence_source_ledger',[row.id,row.holding_id,row.object_key])).rows[0],
storedTotals:async()=>(await nativeBillingOwnerExecutedQuery('billing_rd_evidence_stored_totals',[])).rows[0],
pendingScans:async()=>(await nativeBillingOwnerExecutedQuery('billing_rd_evidence_pending_scans',[])).rows[0],
recordReconciliation:({id,input,uploadFrozen,ready,report,pending,now})=>nativeBillingOwnerExecutedQuery('reconciliation_run', [id,input.mode,uploadFrozen,input.verifyChecksums,input.scanner.engine,input.scanner.definitionUpdatedAt,ready,JSON.stringify({scanPending:pending,...report}),now]),
};return createBillingEvidence({repository,uploadsFrozen:attachmentUploadsFrozen,now:Date.now,id:randomUUID,objectHead:key=>store.head(key),objectBytes:async key=>{const object=await store.get(key);return object?new Uint8Array(await object.arrayBuffer()):null},listObjects:cursor=>store.list({cursor,limit:1000}),hash:bytes=>createHash('sha256').update(bytes).digest('hex')})}
export async function billingEvidenceSources():Promise<BillingEvidenceSource[]>{
const invalid=():never=>{throw new ApiError(503,'NATIVE_BILLING_RESPONSE_INVALID','The native Billing owner statement was invalid.')};
const changed=():never=>{throw new ApiError(503,'NATIVE_BILLING_EVIDENCE_SNAPSHOT_CHANGED','Billing evidence changed during reconciliation; retry the reconciliation.')};
const snapshot=async():Promise<{count:number;digest:string}>=>{const row=(await nativeBillingOwnerExecutedQuery('billing_rd_evidence_sources_snapshot',[])).rows[0] as {source_count?:unknown;digest?:unknown}|undefined;if(!row||typeof row.source_count!=='number'||!Number.isSafeInteger(row.source_count)||row.source_count<0||typeof row.digest!=='string'||!/^([0-9a-f]{32})?$/.test(row.digest))return invalid();return {count:row.source_count,digest:row.digest}};
const before=await snapshot(),rows:BillingEvidenceSource[]=[],digest=createHash('md5');let afterId:string|null=null,prev='';
for(;;){
const page=(await nativeBillingOwnerExecutedQuery('billing_rd_evidence_sources_page',[afterId])).rows as BillingEvidenceSource[];
for(const row of page){
if(typeof row.id!=='string'||!row.id||row.id<=prev||typeof row.holding_id!=='string'||!row.holding_id||typeof row.object_key!=='string'||!row.object_key||typeof row.sha256!=='string'||!row.sha256||typeof row.source_state!=='string'||!row.source_state||(typeof row.size!=='number'&&typeof row.size!=='string'))return invalid();
prev=row.id;rows.push(row);
digest.update(createHash('md5').update([row.id,row.holding_id,row.object_key,String(row.size),row.sha256,row.source_state].join('\x1f'),'utf8').digest('hex'),'utf8');
if(rows.length>before.count)return changed();
}
if(page.length<500)break;
afterId=page[page.length-1].id;
}
const after=await snapshot(),accumulated=rows.length?digest.digest('hex'):'';
if(rows.length!==before.count||after.count!==before.count||after.digest!==before.digest||accumulated!==before.digest)return changed();
return rows;
}
export const billingEvidenceReadiness=(env:RuntimeEnv)=>nativeEvidence(env).billingEvidenceReadiness();

// Native Billing evidence scan-drain client (mirrors the PMS booking-payment
// drain transport and the native-billing-evidence-page configuration). The
// Rust owner route is the sole drain authority; missing or invalid
// configuration and malformed replies fail closed. Gateway-mapped session
// headers are forwarded only when the caller carries them.
type NativeBillingEvidenceScanConfiguration = Readonly<{ privateBaseUrl: string; timeoutMs: number }>;
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const CONTEXT_HEADERS = ['x-erpx-context-company','x-erpx-context-assignment','x-erpx-context-revision','x-erpx-context-assignment-version','x-erpx-context-user','x-erpx-context-expires-at','x-erpx-platform-role','x-erpx-workspace-branch','x-erpx-workspace-department'] as const;
const unavailable = (code = 'NATIVE_BILLING_EVIDENCE_UNAVAILABLE'): never => { throw new ApiError(503, code, 'The native Billing evidence service is unavailable.'); };
const configurationInvalid = (): never => { throw new ApiError(503, 'NATIVE_BILLING_EVIDENCE_CONFIGURATION_INVALID', 'Billing evidence transport is misconfigured.'); };
function scanConfiguration(): NativeBillingEvidenceScanConfiguration {
  const raw = process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG;
  if (raw === undefined) return unavailable();
  let value: NativeBillingEvidenceScanConfiguration;
  try { value = JSON.parse(raw) as NativeBillingEvidenceScanConfiguration; } catch { return configurationInvalid(); }
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return configurationInvalid(); }
  const port = Number(base.port);
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port || RESERVED_PORTS.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password || value.privateBaseUrl !== base.origin || !Number.isInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return configurationInvalid();
  return value;
}
const boundedText = (value: unknown, maxBytes: number): value is string => typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= maxBytes && !/[\u0000-\u001f\u007f]/.test(value);
const record = (value: unknown): value is Record<string, unknown> => value !== null && typeof value === 'object' && !Array.isArray(value);
export async function nativeDrainBillingEvidenceScans(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  host: string,
  options: { limit?: number; offlineMigration?: boolean } = {},
): Promise<{ processed: number }> {
  if (!/^[a-z0-9_-]{1,128}$/.test(holdingSlug) || !/^[^\s/:]+(:\d+)?$/.test(host))
    throw new ApiError(422, 'NATIVE_BILLING_EVIDENCE_REQUEST_INVALID', 'Use one registered Holding scan drain target.');
  const config = scanConfiguration();
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holdingSlug)}/billing/evidence/scans/drain`, config.privateBaseUrl);
  const headers: Record<string, string> = { host, origin: `https://${host}`, accept: 'application/json', 'cache-control': 'no-cache', 'content-type': 'application/json' };
  const cookie = incoming.get('cookie');
  if (cookie) headers.cookie = cookie;
  for (const name of CONTEXT_HEADERS) { const value = incoming.get(name); if (value) headers[name] = value; }
  if (!cookie && !CONTEXT_HEADERS.some((name) => incoming.get(name))) {
    const secret = process.env.ERPX_BILLING_EVIDENCE_SYSTEM_SECRET;
    if (secret) headers['x-erpx-billing-evidence-system'] = secret;
  }
  let response: Response;
  try {
    response = await nativeRequest(url, { method: 'POST', headers, body: JSON.stringify({ ...(options.limit !== undefined ? { limit: options.limit } : {}), ...(options.offlineMigration !== undefined ? { offlineMigration: options.offlineMigration } : {}) }) }, config.timeoutMs);
  } catch { return unavailable(); }
  if (response.status === 200) {
    const payload: unknown = await response.json().catch((): unknown => null);
    const data = record(payload) && record(payload.data) ? payload.data : undefined;
    if (!data || typeof data.processed !== 'number' || !Number.isSafeInteger(data.processed) || data.processed < 0)
      return unavailable('NATIVE_BILLING_EVIDENCE_RESPONSE_INVALID');
    return { processed: data.processed };
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  const error = record(payload) && record(payload.error) ? payload.error : undefined;
  if (response.status >= 400 && response.status < 500)
    throw new ApiError(response.status, boundedText(error?.code, 200) ? String(error!.code) : 'NATIVE_BILLING_EVIDENCE_FAILED', boundedText(error?.message, 2000) ? String(error!.message) : 'The native Billing evidence request failed.');
  return unavailable();
}
