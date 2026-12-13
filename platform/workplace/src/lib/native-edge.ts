import 'server-only';
import {Agent,request as httpRequest} from 'node:http';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {allowedPrivateLoopbackPort} from '@erpx/platform-native-sdk/loopback';
import {ApiError} from '@erpx/platform-runtime-server/public/http';

/** Shared non-business edge transport: one strict loopback config, the
 * authenticated WorkContext as `x-erpx-context-*` headers, exact Holding
 * Host/Origin, bounded bytes and JSON passthrough. It carries no owner SQL,
 * no fallback and no payload shaping; callers own the route and its payload. */
export type NativeEdgeTarget={origin:string;holdingSlug:string;holdingId:string};
export type NativeEdgeConfig={privateBaseUrl:string;timeoutMs:number;holdings:NativeEdgeTarget[];production?:boolean};
export type NativeEdgeInput={path:string;method?:string;body?:Uint8Array;contentType?:string;idempotencyKey?:string};
export type NativeEdgeReply={status:number;headers:Headers;body:Uint8Array};
export type NativeEdgeTransport=(url:URL,method:string,headers:Headers,body:Uint8Array|undefined,timeout:number,limit:number)=>Promise<NativeEdgeReply>;
const LIMIT=2*1024*1024,HEADER_LIMIT=8192;
const fail=(status:number,code:string):never=>{throw new ApiError(status,code,'The native service is unavailable.');};
const object=(x:unknown):x is Record<string,unknown>=>!!x&&typeof x==='object'&&!Array.isArray(x);
const text=(x:unknown):x is string=>typeof x==='string'&&x.length>0;
const safe=(x:unknown):x is string=>typeof x==='string'&&x.length>0&&x.length<=256&&[...x].every(c=>{const n=c.charCodeAt(0);return n>=32&&n<=126;});
const exact=(v:Record<string,unknown>,keys:readonly string[])=>Object.keys(v).length===keys.length&&keys.every(k=>Object.hasOwn(v,k));
const methods=new Set(['GET','HEAD','POST','PUT','PATCH','DELETE']);

export function nativeEdgeConfig(raw:string):NativeEdgeConfig{
 if(typeof raw!=='string'||Buffer.byteLength(raw)>LIMIT)return fail(503,'NATIVE_EDGE_CONFIGURATION_INVALID');
 let x:unknown;try{x=JSON.parse(raw);}catch{return fail(503,'NATIVE_EDGE_CONFIGURATION_INVALID');}
 if(!object(x)||!Object.keys(x).every(k=>['privateBaseUrl','timeoutMs','holdings','production'].includes(k))||!text(x.privateBaseUrl)||!Number.isSafeInteger(x.timeoutMs)||Number(x.timeoutMs)<250||Number(x.timeoutMs)>30000||x.production!==undefined&&typeof x.production!=='boolean'||!Array.isArray(x.holdings)||!x.holdings.length||x.holdings.length>64)return fail(503,'NATIVE_EDGE_CONFIGURATION_INVALID');
 let base:URL;try{base=new URL(x.privateBaseUrl);}catch{return fail(503,'NATIVE_EDGE_CONFIGURATION_INVALID');}
 if(base!.protocol!=='http:'||!['127.0.0.1','[::1]'].includes(base!.hostname)||!allowedPrivateLoopbackPort(Number(base!.port),x.production===true)||base!.origin!==x.privateBaseUrl||base!.username||base!.password)return fail(503,'NATIVE_EDGE_CONFIGURATION_INVALID');
 const slugs=new Set<string>(),hosts=new Set<string>(),ids=new Set<string>();
 for(const h of x.holdings as unknown[]){
  if(!object(h)||!exact(h,['origin','holdingSlug','holdingId'])||!text(h.origin)||!text(h.holdingId)||!text(h.holdingSlug)||!/^[a-z0-9_-]{1,128}$/.test(h.holdingSlug))return fail(503,'NATIVE_EDGE_CONFIGURATION_INVALID');
  let origin:URL;try{origin=new URL(h.origin);}catch{return fail(503,'NATIVE_EDGE_CONFIGURATION_INVALID');}
  if(origin!.protocol!=='https:'||origin!.origin!==h.origin||origin!.username||origin!.password||origin!.port||!origin!.hostname.includes('.')||/^\d{1,3}(?:\.\d{1,3}){3}$/.test(origin!.hostname)||!origin!.hostname.split('.').every(p=>/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(p))||slugs.has(h.holdingSlug as string)||hosts.has(origin!.host)||ids.has(h.holdingId as string))return fail(503,'NATIVE_EDGE_CONFIGURATION_INVALID');
  slugs.add(h.holdingSlug as string);hosts.add(origin!.host);ids.add(h.holdingId as string);
 }
 return x as NativeEdgeConfig;
}

const direct:NativeEdgeTransport=(url,method,headers,body,timeout,limit)=>new Promise((resolve,reject)=>{
 const controller=new AbortController(),timer=setTimeout(()=>controller.abort(),timeout),agent=new Agent({keepAlive:false,maxSockets:1,proxyEnv:{} as import('node:http').ProxyEnv});
 const req=httpRequest(url,{method,headers:Object.fromEntries(headers),agent,signal:controller.signal,maxHeaderSize:8192},res=>{
  const chunks:Buffer[]=[];let size=0;
  res.on('data',(chunk:Buffer)=>{size+=chunk.length;if(size>limit){res.destroy(Error('response limit'));return;}chunks.push(chunk);});
  res.on('error',reject);
  res.on('end',()=>{const h=new Headers();for(let i=0;i<res.rawHeaders.length;i+=2)h.append(res.rawHeaders[i]!,res.rawHeaders[i+1]!);resolve({status:res.statusCode??502,headers:h,body:Buffer.concat(chunks)});});
 });
 req.on('error',reject);req.on('close',()=>{clearTimeout(timer);agent.destroy();});req.end(body);
});

export function createNativeEdge(raw:string,transport:NativeEdgeTransport=direct){
 const settings=nativeEdgeConfig(raw);
 return async(request:Request,actor:WorkContext,input:NativeEdgeInput):Promise<Response>=>{
  const holding=settings.holdings.find(h=>h.holdingSlug===actor.holdingSlug);
  if(!holding)return fail(503,'NATIVE_EDGE_NOT_CONFIGURED');
  if(request.headers.get('host')!==new URL(holding.origin).host||actor.holdingId!==holding.holdingId||!actor.authority)return fail(403,'NATIVE_EDGE_AUTHORITY_INVALID');
  if(!safe(actor.companyId)||!safe(actor.assignmentId)||!Number.isSafeInteger(actor.authority.revision)||actor.authority.revision<0||!Number.isSafeInteger(actor.authority.assignmentVersion)||actor.authority.assignmentVersion<0||!object(actor.scope)||!['holding','branch','department'].includes(actor.scope.kind))return fail(403,'NATIVE_EDGE_AUTHORITY_INVALID');
  if(actor.scope.kind!=='holding'&&actor.scope.branchSlug&&!safe(actor.scope.branchSlug))return fail(403,'NATIVE_EDGE_AUTHORITY_INVALID');
  if(actor.scope.kind==='department'&&actor.scope.departmentSlug&&!safe(actor.scope.departmentSlug))return fail(403,'NATIVE_EDGE_AUTHORITY_INVALID');
  const captured={'x-erpx-context-company':actor.companyId,'x-erpx-context-assignment':actor.assignmentId,'x-erpx-context-revision':String(actor.authority.revision),'x-erpx-context-assignment-version':String(actor.authority.assignmentVersion)};
  // The authenticated actor is the source of truth. A rendered header that
  // disagrees is a stale work context; a missing one is simply set below.
  if(Object.entries(captured).some(([name,value])=>{const seen=request.headers.get(name);return seen!==null&&seen!==value;}))return fail(409,'WORK_CONTEXT_CHANGED');
  const origin=request.headers.get('origin');
  if(origin&&origin!==holding.origin)return fail(403,'NATIVE_EDGE_AUTHORITY_INVALID');
  const method=(input.method??request.method).toUpperCase();
  if(!methods.has(method)||!text(input.path)||input.path.length>2048||!input.path.startsWith('/')||input.path.startsWith('//')||/[\s\\]/.test(input.path)||[...input.path].some(c=>c.charCodeAt(0)<32))return fail(422,'NATIVE_EDGE_REQUEST_INVALID');
  if((method==='GET'||method==='HEAD')&&input.body?.byteLength)return fail(422,'NATIVE_EDGE_REQUEST_INVALID');
  if(input.body&&input.body.byteLength>LIMIT)return fail(413,'NATIVE_EDGE_BODY_LIMIT');
  if(input.idempotencyKey!==undefined&&(!text(input.idempotencyKey)||input.idempotencyKey.length>128||[...input.idempotencyKey].some(c=>c.charCodeAt(0)<32||c.charCodeAt(0)===127)))return fail(422,'NATIVE_EDGE_REQUEST_INVALID');
  const routePath=input.path.split('?')[0]!;
  if(routePath.includes('#')||routePath.split('/').some(s=>{const d=s.toLowerCase().replaceAll('%2e','.');return d==='.'||d==='..';}))return fail(422,'NATIVE_EDGE_REQUEST_INVALID');
  let url:URL;try{url=new URL(input.path,settings.privateBaseUrl);}catch{return fail(422,'NATIVE_EDGE_REQUEST_INVALID');}
  if(url!.origin!==settings.privateBaseUrl||url!.username||url!.password)return fail(422,'NATIVE_EDGE_REQUEST_INVALID');
  const headers=new Headers({host:new URL(holding.origin).host,accept:'application/json',...captured});
  for(const name of ['cookie','origin'] as const){const value=name==='origin'?origin:request.headers.get(name);if(value){if(Buffer.byteLength(value)>HEADER_LIMIT)return fail(503,'NATIVE_EDGE_HEADER_LIMIT');headers.set(name,value);}}
  if(actor.scope.kind!=='holding'&&actor.scope.branchSlug)headers.set('x-erpx-workspace-branch',actor.scope.branchSlug);
  if(actor.scope.kind==='department'&&actor.scope.departmentSlug)headers.set('x-erpx-workspace-department',actor.scope.departmentSlug);
  if(input.idempotencyKey)headers.set('idempotency-key',input.idempotencyKey);
  const contentType=input.contentType??(input.body?request.headers.get('content-type'):null);
  if(input.body&&contentType&&(Buffer.byteLength(contentType)>HEADER_LIMIT||[...contentType].some(c=>c.charCodeAt(0)<32||c.charCodeAt(0)===127)))return fail(422,'NATIVE_EDGE_REQUEST_INVALID');
  if(input.body&&contentType)headers.set('content-type',contentType);
  let result:NativeEdgeReply;
  try{result=await transport(url!,method,headers,input.body,settings.timeoutMs,LIMIT);}catch{return fail(503,'NATIVE_EDGE_UNAVAILABLE');}
  const reply=result!;
  if(!Number.isSafeInteger(reply.status)||reply.status<200||reply.status>599||!(reply.body instanceof Uint8Array)||reply.body.byteLength>LIMIT)return fail(503,'NATIVE_EDGE_RESPONSE_INVALID');
  if(reply.status>=300&&reply.status<400)return fail(503,'NATIVE_EDGE_RESPONSE_INVALID');
  const headersOut={'Cache-Control':'private, no-store','content-type':'application/json'} as const;
  if(method==='HEAD')return new Response(null,{status:reply.status,headers:headersOut});
  if(reply.status===204||reply.status===205){if(reply.body.byteLength)return fail(503,'NATIVE_EDGE_RESPONSE_INVALID');return new Response(null,{status:reply.status,headers:headersOut});}
  let v:unknown;try{v=JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(reply.body));}catch{return fail(503,'NATIVE_EDGE_RESPONSE_INVALID');}
  const bytes=Uint8Array.from(reply.body).buffer;
  if(reply.status>=400){
   if(!object(v)||!object(v.error)||!text(v.error.code)||!text(v.error.message))return fail(503,'NATIVE_EDGE_RESPONSE_INVALID');
   return new Response(bytes,{status:reply.status,headers:headersOut});
  }
  if(reply.headers.get('content-type')?.split(';')[0]?.trim().toLowerCase()!=='application/json')return fail(503,'NATIVE_EDGE_RESPONSE_INVALID');
  return new Response(bytes,{status:reply.status,headers:headersOut});
 };
}
