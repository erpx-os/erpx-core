import {legalPortalSharesDisplay,legalPortalPreferenceDisplay} from '@erpx/legal-ui/lib/portal-display';
import {legalPortalSnapshot} from '@erpx/legal-ui/lib/portal-snapshot';

import { LegalPortal } from "@erpx/legal-ui/components/legal-portal";
import { legalPortalQuickAccess } from "@erpx/work-projection-server/public/portal-quick-access";
import { redirect } from "next/navigation";
import { headers } from "next/headers";
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeRequest} from "@erpx/platform-runtime-server/public/native-http";
// Strict fail-closed page bridge for the mounted native Legal portal snapshot
// route (GET /api/legal-portal/{holdingSlug}/presentation-snapshot?share=,
// native_r3_legal_portal router_with_snapshot). Mirrors the nativeLegalPortalDetail
// transport in ../api/legal-portal/[holdingSlug]/native-portal exactly: same
// ERPX_NATIVE_LEGAL_PORTAL_CONFIG settings validation, Holding target by
// host+slug, host/origin/cookie forwarding, {error:{code,message}} -> ApiError
// mapping and {data} envelope. The native owner runs the list+selected-detail
// snapshot transaction (portal.view audit, purchase controls) and the
// preference read; this page emits no SQL and has no TypeScript fallback.
type Holding={origin:string;holdingSlug:string;holdingId:string};
type Settings={privateBaseUrl:string;timeoutMs:number;holdings:Holding[]};
const unavailable=()=>new ApiError(503,'NATIVE_LEGAL_PORTAL_UNAVAILABLE','The native Legal portal service is unavailable.');
const invalidConfig=()=>new ApiError(503,'NATIVE_LEGAL_PORTAL_CONFIGURATION_INVALID','The native Legal portal transport is misconfigured.');
const invalidReply=()=>new ApiError(503,'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID','The native Legal portal reply was invalid.');
const text=(v:unknown,max=1024):v is string=>typeof v==='string'&&v.length>0&&new TextEncoder().encode(v).length<=max;
const safe=(v:unknown,min:number):v is number=>typeof v==='number'&&Number.isSafeInteger(v)&&v>=min;
function settings():Settings{
 const raw=process.env.ERPX_NATIVE_LEGAL_PORTAL_CONFIG;
 if(raw===undefined)throw unavailable();
 let value:Record<string,unknown>;
 try{value=JSON.parse(raw) as Record<string,unknown>;}catch{throw invalidConfig();}
 if(!value||typeof value!=='object'||Array.isArray(value))throw invalidConfig();
 let base:URL;try{base=new URL(String(value.privateBaseUrl));}catch{throw invalidConfig();}
 const timeoutMs=value.timeoutMs;
 if(base.protocol!=='http:'||!['127.0.0.1','[::1]'].includes(base.hostname)||!base.port||base.username||base.password||base.origin!==String(value.privateBaseUrl)||!Number.isInteger(timeoutMs)||(timeoutMs as number)<250||(timeoutMs as number)>30_000||!Array.isArray(value.holdings)||value.holdings.length<1||value.holdings.length>64)throw invalidConfig();
 const hosts=new Set<string>();
 for(const h of value.holdings as Holding[]){
  if(!h||typeof h!=='object')throw invalidConfig();
  let u:URL;try{u=new URL(String(h.origin));}catch{throw invalidConfig();}
  if(u.protocol!=='https:'||String(h.origin)!==u.origin||u.username||u.password||typeof h.holdingSlug!=='string'||!/^[a-z0-9_-]{1,128}$/.test(h.holdingSlug)||!text(h.holdingId,200)||hosts.has(u.host))throw invalidConfig();
  hosts.add(u.host);
 }
 return{privateBaseUrl:base.origin,timeoutMs:timeoutMs as number,holdings:value.holdings as Holding[]};
}
async function fail(response:Response){const value=await response.json().catch(()=>null) as {error?:{code?:unknown;message?:unknown}}|null;const code=typeof value?.error?.code==='string'&&value.error.code?value.error.code:'NATIVE_LEGAL_PORTAL_FAILED';const message=typeof value?.error?.message==='string'&&value.error.message?value.error.message:'The native Legal portal service is unavailable.';throw new ApiError(response.status,code,message);}
const SHARE_KEYS=['checksum','document_id','expires_at','id','name','user_id','version'];
function shares(value:unknown):value is Record<string,unknown>[]{
 return Array.isArray(value)&&value.length<=100&&value.every(row=>{
  if(!row||typeof row!=='object'||Array.isArray(row))return false;
  const r=row as Record<string,unknown>;
  return Object.keys(r).sort().join(',')===SHARE_KEYS.join(',')&&text(r.id)&&text(r.document_id)&&text(r.name)&&text(r.checksum)&&safe(r.expires_at,1)&&safe(r.version,0)&&(r.user_id===null||text(r.user_id));
 });
}
function preference(value:unknown):value is {pinnedIds:string[]|null;version:number}{
 if(!value||typeof value!=='object'||Array.isArray(value))return false;
 const p=value as {pinnedIds?:unknown;version?:unknown};
 if(Object.keys(p).sort().join(',')!=='pinnedIds,version'||!safe(p.version,0))return false;
 if(p.pinnedIds===null)return true;
 return Array.isArray(p.pinnedIds)&&p.pinnedIds.length<=6&&p.pinnedIds.every(id=>typeof id==='string'&&id.length>=1&&id.length<=240)&&new Set(p.pinnedIds).size===p.pinnedIds.length;
}
const DETAIL_KEYS=['billing','comments','doc','envelopes','kind','shareId'];
const DETAIL_ROW=(v:unknown)=>!!v&&typeof v==='object'&&!Array.isArray(v);
const DETAIL_ROWS=(v:unknown)=>Array.isArray(v)&&v.every(DETAIL_ROW);
function snapshotDetail(value:unknown,selectedShareId:string|undefined):value is Record<string,unknown>{
 if(!DETAIL_ROW(value))return false;
 const d=value as Record<string,unknown>,keys=Object.keys(d);
 // Exact native snapshot-detail keys: portalDetail fields plus
 // signingEnabled:false, plus purchase only when the native owner includes
 // it (omitted, never null, at disabled enforcement).
 if(!DETAIL_KEYS.every(key=>keys.includes(key))||!keys.every(key=>DETAIL_KEYS.includes(key)||key==='signingEnabled'||key==='purchase'))return false;
 if(d.signingEnabled!==false)return false;
 if(selectedShareId!==undefined?d.shareId!==selectedShareId:!text(d.shareId))return false;
 if(!text(d.kind)||!(d.doc===null||DETAIL_ROW(d.doc))||!DETAIL_ROWS(d.comments)||!DETAIL_ROWS(d.envelopes)||!DETAIL_ROWS(d.billing))return false;
 if(!('purchase' in d))return true;
 const purchase=d.purchase;
 if(!DETAIL_ROW(purchase))return false;
 const p=purchase as Record<string,unknown>;
 return Object.keys(p).sort().join(',')==='history,revision,settleExisting'&&typeof p.settleExisting==='boolean'&&typeof p.history==='boolean'&&text(p.revision);
}
type NativeSnapshot={initial:Record<string,unknown>[];initialDetail?:Record<string,unknown>;preferences:{pinnedIds:string[]|null;version:number};commandScope:string};
function snapshot(value:unknown,selectedShareId:string|undefined):value is NativeSnapshot{
 if(!DETAIL_ROW(value))return false;
 const s=value as Record<string,unknown>,keys=Object.keys(s);
 if(!keys.every(key=>key==='initial'||key==='initialDetail'||key==='preferences'||key==='commandScope'))return false;
 if(!keys.includes('initial')||!keys.includes('preferences')||!keys.includes('commandScope'))return false;
 // initialDetail is present exactly when a share was selected.
 if(selectedShareId===undefined?keys.includes('initialDetail'):!keys.includes('initialDetail'))return false;
 return shares(s.initial)&&preference(s.preferences)&&typeof s.commandScope==='string'&&/^[0-9a-f]{64}$/.test(s.commandScope)&&(!keys.includes('initialDetail')||snapshotDetail(s.initialDetail,selectedShareId));
}
/** Exact native presentation snapshot {initial, initialDetail?, preferences,
 * commandScope} for the verified Holding actor; never a TS substitute. */
async function nativeLegalPortalSnapshot(holdingSlug:string,selectedShareId?:string):Promise<NativeSnapshot>{
 const config=settings(),incoming=await headers(),host=incoming.get('host');
 const target=config.holdings.find(h=>new URL(h.origin).host===host&&h.holdingSlug===holdingSlug);
 if(!target)throw new ApiError(404,'NOT_FOUND','Not found.');
 const out:Record<string,string>={host:new URL(target.origin).host,accept:'application/json','cache-control':'no-cache'};
 const origin=incoming.get('origin');if(origin)out.origin=origin;
 const cookie=incoming.get('cookie');if(cookie)out.cookie=cookie;
 const suffix=selectedShareId===undefined?'/presentation-snapshot':`/presentation-snapshot?share=${encodeURIComponent(selectedShareId)}`;
 let response:Response;
 try{response=await nativeRequest(new URL(`/api/legal-portal/${encodeURIComponent(holdingSlug)}${suffix}`,config.privateBaseUrl),{method:'GET',headers:out},config.timeoutMs);}
 catch{throw unavailable();}
 if(!response.ok)await fail(response);
 let value:unknown;
 try{value=await response.json();}catch{throw invalidReply();}
 if(!value||typeof value!=='object'||Array.isArray(value)||!('data' in value))throw invalidReply();
 const data=(value as {data:unknown}).data;
 if(!snapshot(data,selectedShareId))throw invalidReply();
 return data;
}
export const dynamic = "force-dynamic";
export default async function Page({
  params,
  searchParams,
}: {
  params: Promise<{ holdingSlug: string }>;
  searchParams: Promise<{ share?: string | string[] }>;
}) {
  const { holdingSlug } = await params,requestedShare=(await searchParams).share,initialShareId=typeof requestedShare==='string'?requestedShare:undefined,returnPath=`/legal-portal/${encodeURIComponent(holdingSlug)}`+(initialShareId?'?'+new URLSearchParams({share:initialShareId}):''),
    {initial,initialDetail:detail,preferences,commandScope}=await nativeLegalPortalSnapshot(holdingSlug,initialShareId).catch((error) => {
      if (error instanceof Error && error.message === "UNAUTHENTICATED"||error instanceof ApiError&&error.status===401)
        redirect(
          `/login?next=${encodeURIComponent(returnPath)}`,
        );
      throw error;
    });
  const items = legalPortalQuickAccess(holdingSlug, initial);
  const initialDetail=detail?legalPortalSnapshot(detail):undefined;
  return (
    <LegalPortal
      key={`${commandScope}:${initialShareId ?? "shared-documents"}`}
      slug={holdingSlug}
      commandScope={commandScope}
      initial={legalPortalSharesDisplay(initial)}
      initialShareId={initialShareId}
      initialDetail={initialDetail}
      quickAccessItems={items}
      quickAccessPreferences={legalPortalPreferenceDisplay(preferences)}
    />
  );
}
