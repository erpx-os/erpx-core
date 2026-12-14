import 'server-only';
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {nativeRequest} from "@erpx/platform-runtime-server/public/native-http";
// Strict fail-closed transport for the mounted native Legal portal list and
// quick-access routes (native_r3_legal_portal router in private_development_api,
// authority from legal_portal_authority). The owner executes the share SELECT
// and the preference transaction; this bridge emits no SQL and has no
// TypeScript fallback: missing/invalid config, an unmatched Holding, a
// transport failure or a drifted reply all fail closed. The native detail
// view records the portal.view audit owner-side; the native download
// returns raw bytes (see nativeLegalPortalDownload below), the upload
// binds owner-side and the command executes owner-side.
type Holding={origin:string;holdingSlug:string;holdingId:string};
type Settings={privateBaseUrl:string;timeoutMs:number;holdings:Holding[]};
type Change={pinnedIds:string[]|null;expectedVersion:number;requestKey:string};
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
async function call(request:Request,holdingSlug:string,suffix:string,method:'GET'|'POST',body?:string,key?:string):Promise<unknown>{
 const config=settings();
 const host=request.headers.get('host');
 const target=config.holdings.find(h=>new URL(h.origin).host===host&&h.holdingSlug===holdingSlug);
 if(!target)throw new ApiError(404,'NOT_FOUND','Not found.');
 const out:Record<string,string>={host:new URL(target.origin).host,accept:'application/json','cache-control':'no-cache'};
 const origin=request.headers.get('origin');if(origin)out.origin=origin;
 const cookie=request.headers.get('cookie');if(cookie)out.cookie=cookie;
 if(key)out['idempotency-key']=key;
 if(body!==undefined)out['content-type']='application/json';
 let response:Response;
 try{response=await nativeRequest(new URL(`/api/legal-portal/${encodeURIComponent(holdingSlug)}${suffix}`,config.privateBaseUrl),{method,headers:out,body},config.timeoutMs);}
 catch{throw unavailable();}
 if(!response.ok)await fail(response);
 let value:unknown;
 try{value=await response.json();}catch{throw invalidReply();}
 if(!value||typeof value!=='object'||Array.isArray(value)||!('data' in value))throw invalidReply();
 return (value as {data:unknown}).data;
}
// Raw-byte sibling of call(): the native download returns the original file
// bytes (not a JSON {data} envelope) with Content-Type/Content-Disposition
// headers the native owner sets. Same fail-closed config, Holding target
// and host/origin/cookie forwarding; error replies map through fail() so a
// native denial keeps its status/code (the native handler records the
// denied audit owner-side before replying).
async function callRaw(request:Request,holdingSlug:string,suffix:string):Promise<Response>{
 const config=settings();
 const host=request.headers.get('host');
 const target=config.holdings.find(h=>new URL(h.origin).host===host&&h.holdingSlug===holdingSlug);
 if(!target)throw new ApiError(404,'NOT_FOUND','Not found.');
 const out:Record<string,string>={host:new URL(target.origin).host,accept:'*/*','cache-control':'no-cache'};
 const origin=request.headers.get('origin');if(origin)out.origin=origin;
 const cookie=request.headers.get('cookie');if(cookie)out.cookie=cookie;
 let response:Response;
 try{response=await nativeRequest(new URL(`/api/legal-portal/${encodeURIComponent(holdingSlug)}${suffix}`,config.privateBaseUrl),{method:'GET',headers:out},config.timeoutMs);}
 catch{throw unavailable();}
 if(!response.ok)await fail(response);
 return response;
}
const DOWNLOAD_HEADERS=['content-type','content-disposition','cache-control','x-content-type-options'];
/** Native Legal portal download: raw original bytes with the native
 * attachment headers preserved; never a TypeScript substitute. */
export async function nativeLegalPortalDownload(request:Request,holdingSlug:string,shareId:string){
 const response=await callRaw(request,holdingSlug,`/${encodeURIComponent(shareId)}/download`);
 const headers:Record<string,string>={};
 for(const name of DOWNLOAD_HEADERS){const value=response.headers.get(name);if(value)headers[name]=value;}
 if(!headers['content-type']||!headers['content-disposition'])throw invalidReply();
 let body:ArrayBuffer;
 try{body=await response.arrayBuffer();}catch{throw invalidReply();}
 return new Response(body,{status:200,headers});
}
// Upload sibling of call(): POST the route-bounded raw bytes with the
// file Content-Type, the decoded-then-reencoded X-File-Name, the
// Idempotency-Key and the recovery header forwarded verbatim. The JSON
// {data} reply is shape-pinned to the applied receipt ({id}) or the
// status-v1 not-applied recovery outcome; errors map through fail().
async function callUpload(request:Request,holdingSlug:string,suffix:string,name:string,mediaType:string,body:Uint8Array,key:string):Promise<unknown>{
 const config=settings();
 const host=request.headers.get('host');
 const target=config.holdings.find(h=>new URL(h.origin).host===host&&h.holdingSlug===holdingSlug);
 if(!target)throw new ApiError(404,'NOT_FOUND','Not found.');
 const out:Record<string,string>={host:new URL(target.origin).host,accept:'application/json','cache-control':'no-cache','x-file-name':encodeURIComponent(name),'idempotency-key':key};
 const origin=request.headers.get('origin');if(origin)out.origin=origin;
 const cookie=request.headers.get('cookie');if(cookie)out.cookie=cookie;
 if(mediaType)out['content-type']=mediaType;
 const recovery=request.headers.get('x-legal-upload-recovery');if(recovery)out['x-legal-upload-recovery']=recovery;
 let response:Response;
 try{response=await nativeRequest(new URL(`/api/legal-portal/${encodeURIComponent(holdingSlug)}${suffix}`,config.privateBaseUrl),{method:'POST',headers:out,body},config.timeoutMs);}
 catch{throw unavailable();}
 if(!response.ok)await fail(response);
 let value:unknown;
 try{value=await response.json();}catch{throw invalidReply();}
 if(!value||typeof value!=='object'||Array.isArray(value)||!('data' in value))throw invalidReply();
 return (value as {data:unknown}).data;
}
function uploadOutcome(value:unknown,key:string):value is Record<string,unknown>{
 const row=(v:unknown)=>!!v&&typeof v==='object'&&!Array.isArray(v);
 if(!row(value))return false;
 const d=value as Record<string,unknown>,keys=Object.keys(d).sort().join(',');
 if(keys==='id')return d.id===key;
 if(keys!=='uploadOutcome'||!row(d.uploadOutcome))return false;
 const o=d.uploadOutcome as Record<string,unknown>;
 return Object.keys(o).sort().join(',')==='id,outcome,requestFingerprint'&&o.id===key&&o.outcome==='not-applied'&&typeof o.requestFingerprint==='string'&&/^[a-f0-9]{64}$/.test(o.requestFingerprint);
}
/** Native Legal portal upload: bounded PDF/DOCX bytes stage, bind and
 * receipt-replay owner-side, with the status-v1 recovery continuation;
 * never a TypeScript substitute. */
export async function nativeLegalPortalUpload(request:Request,holdingSlug:string,shareId:string,name:string,mediaType:string,bytes:Uint8Array,key:string){
 const data=await callUpload(request,holdingSlug,`/${encodeURIComponent(shareId)}/upload`,name,mediaType,bytes,key);
 if(!uploadOutcome(data,key))throw invalidReply();
 return data;
}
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
/** Exact native share list for the verified Holding actor; never a TS substitute. */
export async function nativeLegalPortalList(request:Request,holdingSlug:string){
 const data=await call(request,holdingSlug,'','GET');
 if(!shares(data))throw invalidReply();
 return data;
}
const DETAIL_KEYS=['billing','comments','doc','envelopes','kind','shareId'];
function detail(value:unknown,shareId:string):value is Record<string,unknown>{
 const row=(v:unknown)=>!!v&&typeof v==='object'&&!Array.isArray(v);
 const rows=(v:unknown)=>Array.isArray(v)&&v.every(row);
 if(!row(value))return false;
 const d=value as Record<string,unknown>;
 return Object.keys(d).sort().join(',')===DETAIL_KEYS.join(',')&&d.shareId===shareId&&text(d.kind)&&(d.doc===null||row(d.doc))&&rows(d.comments)&&rows(d.envelopes)&&rows(d.billing);
}
/** Exact native share detail for the verified Holding actor. The native
 * owner records the portal.view audit; signing stays disabled here. */
export async function nativeLegalPortalDetail(request:Request,holdingSlug:string,shareId:string){
 const data=await call(request,holdingSlug,`/${encodeURIComponent(shareId)}`,'GET');
 if(!detail(data,shareId))throw invalidReply();
 return {...data,signingEnabled:false as const};
}
/** Native Legal portal command (accept/comment/view/billing.submit;
 * sign/decline refused owner-side): the reply is shape-pinned to the
 * applied receipt ({id}); errors map through fail(). */
export async function nativeLegalPortalCommand(request:Request,holdingSlug:string,raw:unknown,key:string){
 const data=await call(request,holdingSlug,'','POST',JSON.stringify(raw),key);
 if(!data||typeof data!=='object'||Array.isArray(data)||Object.keys(data).sort().join(',')!=='id'||!text((data as {id?:unknown}).id))throw invalidReply();
 return data;
}
/** Native Legal portal catch-all for unmatched sub-paths: the native
 * fallback resolves the portal context owner-side (the retired TS
 * portalContext) and then refuses with NOT_FOUND; this bridge only
 * forwards method, suffix, session headers and the command key, maps the
 * native error envelope through fail(), and fails closed on any success
 * reply (the fallback never succeeds for a portal path). */
export async function nativeLegalPortalUnknown(request:Request,holdingSlug:string,suffix:string,method:'GET'|'POST',key?:string):Promise<never>{
 const config=settings();
 const host=request.headers.get('host');
 const target=config.holdings.find(h=>new URL(h.origin).host===host&&h.holdingSlug===holdingSlug);
 if(!target)throw new ApiError(404,'NOT_FOUND','Not found.');
 const out:Record<string,string>={host:new URL(target.origin).host,accept:'application/json','cache-control':'no-cache'};
 const origin=request.headers.get('origin');if(origin)out.origin=origin;
 const cookie=request.headers.get('cookie');if(cookie)out.cookie=cookie;
 if(key)out['idempotency-key']=key;
 let response:Response;
 try{response=await nativeRequest(new URL(`/api/legal-portal/${encodeURIComponent(holdingSlug)}${suffix}`,config.privateBaseUrl),{method,headers:out},config.timeoutMs);}
 catch{throw unavailable();}
 if(!response.ok)await fail(response);
 throw invalidReply();
}
/** Native enrollment-continuation recheck (wave-3
 * PgPortalEnrollmentRecheck behind the native continue ingress): the
 * verified central account is rechecked against the retained share
 * owner-side; this bridge only forwards the session headers, maps the
 * native error envelope through fail(), and shape-pins the reply to the
 * exact retired target `/legal-portal/{slug}?share={id}` (slug
 * encodeURIComponent, id URLSearchParams form-encoded, matching
 * enrollment_recheck_target). A GET navigation carries no command key,
 * exactly like the retired continuation. */
export async function nativeLegalPortalEnrollmentRecheck(request:Request,holdingSlug:string,shareId:string){
 const data=await call(request,holdingSlug,`/continue?share=${encodeURIComponent(shareId)}`,'GET');
 const expected=`/legal-portal/${encodeURIComponent(holdingSlug)}?${new URLSearchParams({share:shareId})}`;
 if(!data||typeof data!=='object'||Array.isArray(data)||Object.keys(data).sort().join(',')!=='target'||(data as {target?:unknown}).target!==expected)throw invalidReply();
 return expected;
}
/** Native Legal portal enrollment (enroll_router ingress,
 * POST /api/legal-portal/enroll): forwards the route-bounded raw body
 * (16 KB, the retired bound and the native ENROLL_BODY_LIMIT) with the
 * host/origin/cookie headers the native account-host and origin guards
 * check owner-side; no command key (the retired enroll contract carries
 * none). The reply is shape-pinned to {enrolled:true}; errors map
 * through fail(). */
export async function nativeLegalPortalEnroll(request:Request,body:Uint8Array){
 const config=settings();
 const out:Record<string,string>={accept:'application/json','cache-control':'no-cache','content-type':'application/json'};
 const host=request.headers.get('host');if(host)out.host=host;
 const origin=request.headers.get('origin');if(origin)out.origin=origin;
 const cookie=request.headers.get('cookie');if(cookie)out.cookie=cookie;
 let response:Response;
 try{response=await nativeRequest(new URL('/api/legal-portal/enroll',config.privateBaseUrl),{method:'POST',headers:out,body},config.timeoutMs);}
 catch{throw unavailable();}
 if(!response.ok)await fail(response);
 let value:unknown;
 try{value=await response.json();}catch{throw invalidReply();}
 if(!value||typeof value!=='object'||Array.isArray(value)||!('data' in value))throw invalidReply();
 const data=(value as {data:unknown}).data;
 if(!data||typeof data!=='object'||Array.isArray(data)||Object.keys(data).sort().join(',')!=='enrolled'||(data as {enrolled?:unknown}).enrolled!==true)throw invalidReply();
 return data;
}
/** Native Legal portal quick-access read (no change) or write (change). */
export async function nativeLegalPortalQuickAccess(request:Request,holdingSlug:string,change?:Change){
 const data=change===undefined
  ? await call(request,holdingSlug,'/quick-access','GET')
  : await call(request,holdingSlug,'/quick-access','POST',JSON.stringify({pinnedIds:change.pinnedIds,expectedVersion:change.expectedVersion}),change.requestKey);
 if(!preference(data))throw invalidReply();
 return data;
}
