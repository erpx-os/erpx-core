import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import {requireWorkContext} from "@erpx/identity-access-server/public/authorization";
import {requestPublicOrigin} from "@erpx/manage-erpx-server/public/public-origin";
import {ApiError,errorResponse} from "@erpx/platform-runtime-server/public/http";
import {nativeRequest} from "@erpx/platform-runtime-server/public/native-http";
import {REFUND_CONTEXT_CONFIG_KEY} from "@erpx/pms-server/public/native-refund-command";
export const dynamic='force-dynamic';
type Context={params:Promise<{holdingSlug:string}>};

/**
 * Fail-closed native transport for the staff booking-change composite
 * (`POST …/pms/booking-changes`): the Rust `pms_http` ingress parses the
 * same strict body the retained TS schema accepted (`action`,
 * `reservationId`, trimmed `reason`, `override`, `items`,
 * `proposalToken`) and reads the `Idempotency-Key` header exactly as this
 * route presented it. The raw JSON body and the idempotency key are
 * forwarded untouched; the cookie carries the staff session for the
 * composition authorizer and the configured Holding origin satisfies the
 * native exact-Origin gate. No SQL and no TypeScript fallback: missing or
 * invalid configuration (the same Holding configuration the refund and
 * public-booking transports read) or an unknown Holding is a 503.
 */
const RESERVED_PORTS=new Set([3000,3001,3100,3101,3103,5432,5433,5435,8080]);
const unavailable=(code='NATIVE_PMS_STAFF_BOOKING_CHANGE_UNAVAILABLE'):never=>{
 throw new ApiError(503,code,'The native staff booking-change service is unavailable.');
};
const record=(value:unknown):value is Record<string,unknown>=>
 value!==null&&typeof value==='object'&&!Array.isArray(value);
const text=(value:unknown,max=200):value is string=>
 typeof value==='string'&&value.length>0&&value.length<=max;
const identifier=(value:unknown):value is string=>
 text(value)&&!/[\u0000-\u001f/?#\\]/.test(value as string);
const slug=(value:unknown):value is string=>
 text(value,128)&&/^[a-z0-9_-]+$/.test(value as string);
type Holding=Readonly<{origin:string;holdingSlug:string;holdingId:string}>;
type Settings=Readonly<{privateBaseUrl:string;timeoutMs:number;holdings:readonly Holding[]}>;
function parseSettings(value:unknown):Settings{
 if(!record(value)||typeof value.privateBaseUrl!=='string'||typeof value.timeoutMs!=='number'||
   !Number.isSafeInteger(value.timeoutMs)||value.timeoutMs<250||value.timeoutMs>30_000||
   !Array.isArray(value.holdings)||value.holdings.length<1||value.holdings.length>64)
  return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_CONFIGURATION_INVALID');
 let base:URL;
 try{base=new URL(value.privateBaseUrl);}catch{return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_CONFIGURATION_INVALID');}
 const port=Number(base.port);
 if(base.protocol!=='http:'||!['127.0.0.1','[::1]'].includes(base.hostname)||!base.port||
   RESERVED_PORTS.has(port)||(port>=3200&&port<=3299)||base.username||base.password||
   value.privateBaseUrl!==base.origin)
  return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_CONFIGURATION_INVALID');
 const holdings:Holding[]=[];
 for(const entry of value.holdings as unknown[]){
  if(!record(entry)||!slug(entry.holdingSlug)||!identifier(entry.holdingId)||!text(entry.origin,512))
   return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_CONFIGURATION_INVALID');
  let origin:URL;
  try{origin=new URL(entry.origin);}catch{return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_CONFIGURATION_INVALID');}
  if(origin.protocol!=='https:'||origin.origin!==entry.origin||origin.username||origin.password)
   return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_CONFIGURATION_INVALID');
  holdings.push({origin:entry.origin,holdingSlug:entry.holdingSlug,holdingId:entry.holdingId});
 }
 return {privateBaseUrl:base.origin,timeoutMs:value.timeoutMs,holdings};
}
async function nativeStaffBookingChange(request:Request,holdingId:string,body:unknown):Promise<unknown>{
 const raw=process.env[REFUND_CONTEXT_CONFIG_KEY];
 if(raw===undefined)unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_CONFIGURATION_REQUIRED');
 let parsed:unknown;
 try{parsed=JSON.parse(raw as string);}catch{return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_CONFIGURATION_INVALID');}
 const settings=parseSettings(parsed);
 if(!identifier(holdingId))return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_TARGET_UNAVAILABLE');
 const holding=settings.holdings.find(item=>item.holdingId===holdingId);
 if(!holding)return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_TARGET_UNAVAILABLE');
 const url=new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/pms/booking-changes`,settings.privateBaseUrl);
 const cookie=request.headers.get('cookie'),key=request.headers.get('Idempotency-Key');
 let response:Response;
 try{
  response=await nativeRequest(url,{
   method:'POST',
   headers:{
    host:new URL(holding.origin).host,
    origin:holding.origin,
    'content-type':'application/json',
    accept:'application/json',
    'cache-control':'no-cache',
    ...(key!==null?{'idempotency-key':key}:{}),
    ...(cookie?{cookie}:{}),
   },
   body:JSON.stringify(body),
  },settings.timeoutMs);
 }catch{return unavailable();}
 if(response.status===200){
  const payload=await response.json().catch(():unknown=>null);
  if(!record(payload)||!record(payload.data))return unavailable('NATIVE_PMS_STAFF_BOOKING_CHANGE_RESPONSE_INVALID');
  return payload.data;
 }
 const payload=await response.json().catch(():unknown=>null);
 const error=record(payload)&&record(payload.error)?payload.error:undefined;
 if(response.status>=400&&response.status<500)
  throw new ApiError(response.status,
   text(error?.code,100)?String(error!.code):'PMS_STAFF_BOOKING_CHANGE_FAILED',
   text(error?.message,300)?String(error!.message):'The native staff booking change was rejected.');
 return unavailable();
}
export async function POST(request:Request,{params}:Context){
 try{
  if(request.headers.get('origin')!==requestPublicOrigin(request))throw new ApiError(403,'ORIGIN_FORBIDDEN','Use the ERPX website');
  const {holdingSlug}=await params,actor=await requireWorkContext(holdingSlug);
  const body=await request.json();
  // All staff booking-change actions are native-only: the Rust owner
  // parses the strict body, runs the quote/confirm composite and returns
  // its data here. No TypeScript writer fallback remains on this route.
  return Response.json(canonicalDestinationLinks({data:await nativeStaffBookingChange(request,actor.holdingId,body)}),{headers:{'Cache-Control':'private, no-store'}});
 }catch(error){return errorResponse(error);}
}
