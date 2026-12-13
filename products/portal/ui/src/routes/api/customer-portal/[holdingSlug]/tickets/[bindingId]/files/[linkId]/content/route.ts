import {ApiError,errorResponse} from "@erpx/platform-runtime-server/public/http";
import {nativeRequest} from "@erpx/platform-runtime-server/public/native-http";
export const dynamic='force-dynamic';
type Context={params:Promise<{holdingSlug:string;bindingId:string;linkId:string}>};
type Config={base:string;timeoutMs:number;holdings:{host:string;holdingSlug:string}[]};
/** Missing or invalid configuration fails closed; there is no TypeScript
 * preview fallback. Sanitized preview bytes come from the native Files
 * portal preview port, which verifies the customer session and binding. */
function configuration():Config{
 const raw=process.env.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG;
 if(raw===undefined)throw new ApiError(503,'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE','The native customer portal service is unavailable.');
 let value:Record<string,unknown>;
 try{value=JSON.parse(raw) as Record<string,unknown>;}catch{throw new ApiError(503,'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID','The native customer portal transport is misconfigured.');}
 let base:URL;
 try{base=new URL(String(value.privateBaseUrl));}catch{throw new ApiError(503,'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID','The native customer portal transport is misconfigured.');}
 const timeoutMs=value.timeoutMs;
 function invalid():never{throw new ApiError(503,'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID','The native customer portal transport is misconfigured.');}
 if(base.protocol!=='http:'||!['127.0.0.1','[::1]'].includes(base.hostname)||base.origin!==String(value.privateBaseUrl)||base.username||base.password||
  !Number.isInteger(timeoutMs)||(timeoutMs as number)<250||(timeoutMs as number)>30_000)invalid();
 let holdings:Config['holdings'];
 if(value.holdings!==undefined){
  if(!Array.isArray(value.holdings)||!value.holdings.length||value.holdings.length>64)invalid();
  const hosts=new Set<string>(),slugs=new Set<string>();
  holdings=value.holdings.map(holding=>{
   if(!holding||typeof holding!=='object'||Array.isArray(holding))invalid();
   const entry=holding as Record<string,unknown>;let origin:URL;
   try{origin=new URL(String(entry.origin));}catch{invalid();}
   if(origin.protocol!=='https:'||origin.origin!==entry.origin||origin.username||origin.password||typeof entry.holdingSlug!=='string'||!/^[a-z0-9_-]{1,128}$/.test(entry.holdingSlug)||typeof entry.holdingId!=='string'||!entry.holdingId||hosts.has(origin.host)||slugs.has(entry.holdingSlug as string))invalid();
   hosts.add(origin.host);slugs.add(entry.holdingSlug as string);
   return{host:origin.host,holdingSlug:entry.holdingSlug as string};
  });
 }else{
  if(typeof value.host!=='string'||value.host.length===0||typeof value.holdingSlug!=='string'||!/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug))invalid();
  holdings=[{host:value.host as string,holdingSlug:value.holdingSlug as string}];
 }
 return{base:base.origin,timeoutMs:timeoutMs as number,holdings};
}
export async function GET(request:Request,ctx:Context){try{
 if(new URL(request.url).search||request.headers.has('range'))throw new ApiError(422,'VALIDATION_FAILED','Use the approved sanitized preview without selectors or ranges.');
 const {holdingSlug,bindingId,linkId}=await ctx.params;
 const config=configuration();
 const target=config.holdings.find(h=>h.holdingSlug===holdingSlug);
 if(!target)throw new ApiError(503,'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID','The native customer portal transport is misconfigured.');
 const out:Record<string,string>={host:target.host,'cache-control':'no-cache'};
 const cookie=request.headers.get('cookie');if(cookie)out.cookie=cookie;
 let response:Response;
 try{response=await nativeRequest(new URL(`/api/customer-portal/${encodeURIComponent(holdingSlug)}/tickets/${encodeURIComponent(bindingId)}/files/${encodeURIComponent(linkId)}/content`,config.base),{method:'GET',headers:out},config.timeoutMs);}
 catch{throw new ApiError(503,'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE','The native customer portal service is unavailable.');}
 if(!response.ok){
  const value=await response.json().catch(()=>null) as {error?:{code?:string;message?:string}}|null;
  throw new ApiError(response.status,value?.error?.code??'NATIVE_CUSTOMER_PORTAL_FAILED',value?.error?.message??'The native customer portal service is unavailable.');
 }
 const mediaType=response.headers.get('content-type');
 if(!mediaType)throw new ApiError(503,'NATIVE_CUSTOMER_PORTAL_RESPONSE_INVALID','The native customer portal reply was invalid.');
 return new Response(response.body,{headers:{'Content-Type':mediaType,'Content-Disposition':'inline','Cache-Control':'private, no-store','X-Content-Type-Options':'nosniff','Content-Security-Policy':"sandbox; default-src 'none'",'Accept-Ranges':'none'}});
}catch(error){const response=errorResponse(error);response.headers.set('Cache-Control','private, no-store');return response;}}
