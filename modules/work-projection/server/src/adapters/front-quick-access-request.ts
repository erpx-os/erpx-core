import {ssoAudienceForHost} from '@erpx/platform-runtime-ui/lib/product-hosts';
import 'server-only';
import {currentSession} from '@erpx/identity-access-server/public/authorization';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {frontAppForHost,type FrontHostApp} from '@erpx/platform-shared-ui/lib/front-host';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeRequest} from '@erpx/platform-runtime-server/public/native-http';
import {frontCompanyChoices,frontCompanyItems,frontActionItems,frontActionIds} from './front-quick-access';

type Change={pinnedIds:string[]|null;expectedVersion:number;requestKey:string};
type QuickAccessPreference={pinnedIds:string[]|null;version:number};
type PreferenceScope={surface:string;contextKey:string;availableIds:string[]};
type CommandConfiguration=Readonly<{base:string;host:string;holdingSlug:string;timeoutMs:number}>;

/** The same private loopback transport configuration the native Account
 * profile command already uses. Missing or invalid configuration fails closed;
 * there is no TypeScript SQL, transaction or business fallback. */
function commandConfiguration():CommandConfiguration{
  const raw=process.env.ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG;
  if(raw===undefined)throw new ApiError(503,'SESSION_PREFERENCE_UNAVAILABLE','Personal preferences require their native session transaction.');
  let value:Record<string,unknown>;
  try{value=JSON.parse(raw) as Record<string,unknown>;}catch{throw new ApiError(503,'SESSION_PREFERENCE_CONFIGURATION_INVALID','The native personal preference transport is misconfigured.');}
  let base:URL;
  try{base=new URL(String(value.privateBaseUrl));}catch{throw new ApiError(503,'SESSION_PREFERENCE_CONFIGURATION_INVALID','The native personal preference transport is misconfigured.');}
  const timeoutMs=value.timeoutMs;
  if(base.protocol!=='http:'||!['127.0.0.1','[::1]'].includes(base.hostname)||
   typeof value.host!=='string'||value.host.length===0||
   typeof value.holdingSlug!=='string'||!/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug)||
   !Number.isInteger(timeoutMs)||(timeoutMs as number)<250||(timeoutMs as number)>30_000)
   throw new ApiError(503,'SESSION_PREFERENCE_CONFIGURATION_INVALID','The native personal preference transport is misconfigured.');
  return{base:base.origin,host:value.host,holdingSlug:value.holdingSlug,timeoutMs:timeoutMs as number};
}

/** Byte-identical successor of the retired `quickAccessPreferenceSchema` pins. */
function pinned(value:unknown):string[]|null|undefined{
  if(value===null)return null;
  if(!Array.isArray(value)||value.length>6)return undefined;
  const ids:string[]=[];
  for(const item of value){
    if(typeof item!=='string'||!item||item.length>200||ids.includes(item))return undefined;
    ids.push(item);
  }
  return ids;
}

/** Run the whole personal picker command on the native owner route: one
 * transaction owns the session lock, the session authority, the CAS, the
 * preference and receipt writes, the deferred constraint flush and the second
 * authorization. Only the rendered payload comes back. */
async function nativeSessionPreference(host:string|null,origin:string|null,audience:string|null,
  actor:{userId:string;sessionId:string},scope:PreferenceScope,change?:Change){
  const config=commandConfiguration();
  const headers:Record<string,string>={host:config.host,accept:'application/json','content-type':'application/json','cache-control':'no-cache',
   'x-erpx-context-user':actor.userId,'x-erpx-context-session':actor.sessionId,'x-erpx-preference-host':host??''};
  if(origin)headers.origin=origin;
  if(audience!==null)headers['x-erpx-preference-audience']=audience;
  const payload=JSON.stringify(change===undefined?scope:{...scope,pinnedIds:change.pinnedIds,expectedVersion:change.expectedVersion,requestKey:change.requestKey});
  if(new TextEncoder().encode(payload).length>8192)throw new ApiError(413,'REQUEST_TOO_LARGE','This request is too large.');
  const path=`/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/account/session-preferences${change===undefined?'/read':''}`;
  let response:Response;
  try{
    response=await nativeRequest(new URL(path,config.base),{method:change===undefined?'POST':'PATCH',headers,body:payload},config.timeoutMs);
  }catch{throw new ApiError(503,'SESSION_PREFERENCE_UNAVAILABLE','Personal preferences require their native session transaction.');}
  if(!response.ok){
    const value=await response.json().catch(()=>null) as {error?:{code?:string;message?:string}}|null;
    throw new ApiError(response.status,value?.error?.code??'SESSION_PREFERENCE_FAILED',value?.error?.message??'Your personal shortcuts could not be saved.');
  }
  const value=await response.json().catch(()=>null) as {data?:unknown}|null;
  const data=value?.data;
  if(!data||typeof data!=='object'||Array.isArray(data))throw new ApiError(503,'SESSION_PREFERENCE_UNAVAILABLE','The native personal preference reply was invalid.');
  const row=data as {pinnedIds?:unknown;version?:unknown},ids=pinned(row.pinnedIds);
  if(ids===undefined||!Number.isSafeInteger(row.version)||(row.version as number)<0)
    throw new ApiError(503,'SESSION_PREFERENCE_UNAVAILABLE','The native personal preference reply was invalid.');
  return{pinnedIds:ids,version:row.version as number} satisfies QuickAccessPreference;
}

/** Company choices are an earlier owner-authorized catalogue. Only the current
 * account's picker preference commits here, never a Front role or transaction. */
export async function frontQuickAccessRequest(request:Request,app:FrontHostApp,readChange?:()=>Promise<Change>){
  if(frontAppForHost(request.headers.get('host'))!==app)throw new ApiError(404,'NOT_FOUND','This Front picker is unavailable.');
  const {session,requestHeaders}=await currentSession(),change=readChange?await readChange():undefined,
   input=change?{pinnedIds:change.pinnedIds===null?null:[...change.pinnedIds],expectedVersion:change.expectedVersion,requestKey:change.requestKey}:undefined,
   availableIds=input&&input.pinnedIds&&input.pinnedIds.length?frontCompanyItems(await frontCompanyChoices(app)).map(item=>item.id):[];
  return nativeSessionPreference(requestHeaders.get('host'),requestHeaders.get('origin'),ssoAudienceForHost(requestHeaders.get('host')),
   {userId:session.user.id,sessionId:session.session.id},{surface:'front-picker',contextKey:app,availableIds},input);
}

/** The original Front actor is refreshed after the bounded command body. This
 * is an earlier Holding authority observation, not a cross-database IAM lease;
 * retained preference pins never authorize a later Company business action. */
export async function frontCompanyQuickAccessRequest(request:Request,app:FrontHostApp,initialActor:WorkContext,refreshActor:()=>Promise<WorkContext>,readChange?:()=>Promise<Change>){
  const {session,requestHeaders}=await currentSession(),actorScope=(actor:WorkContext)=>JSON.stringify({userId:actor.userId,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,assignmentId:actor.assignmentId,role:actor.role,authority:actor.authority,iam:actor.iam}),scope=actorScope(initialActor),
   change=readChange?await readChange():undefined,
   input=change?{pinnedIds:change.pinnedIds===null?null:[...change.pinnedIds],expectedVersion:change.expectedVersion,requestKey:change.requestKey}:undefined,
   actor=readChange?await refreshActor():initialActor;
  if(actor.userId!==session.user.id||actorScope(actor)!==scope)throw new ApiError(409,'FRONT_CONTEXT_CHANGED','The original Front role or workspace changed. Reload before saving your shortcuts.');
  const availableIds=frontActionItems(app,actor,'').map(item=>item.id);
  return nativeSessionPreference(requestHeaders.get('host'),requestHeaders.get('origin'),ssoAudienceForHost(requestHeaders.get('host')),
   {userId:session.user.id,sessionId:session.session.id},{surface:'front-'+app,contextKey:actor.companyId,availableIds},input);
}

/** Declared legacy Front sessions keep their personal picker preferences.
 * They grant no Company role or business write; non-empty pins require the
 * current Front role. */
export async function frontLegacyQuickAccessRequest(request:Request,app:FrontHostApp,companyId:string,input?:Change){
  const {session,requestHeaders}=await currentSession(),
   change=input?{pinnedIds:input.pinnedIds===null?null:[...input.pinnedIds],expectedVersion:input.expectedVersion,requestKey:input.requestKey}:undefined;
  return nativeSessionPreference(requestHeaders.get('host'),requestHeaders.get('origin'),ssoAudienceForHost(requestHeaders.get('host')),
   {userId:session.user.id,sessionId:session.session.id},{surface:'front-'+app,contextKey:companyId,availableIds:frontActionIds(app)},change);
}