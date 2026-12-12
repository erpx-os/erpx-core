import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import {z} from "zod";
import {requireWorkContext} from "@erpx/identity-access-server/public/authorization";
import {requestPublicOrigin} from "@erpx/manage-erpx-server/public/public-origin";
import {ApiError,errorResponse} from "@erpx/platform-runtime-server/public/http";
import {nativeRequest} from "@erpx/platform-runtime-server/public/native-http";
import {REFUND_CONTEXT_CONFIG_KEY} from "@erpx/pms-server/public/native-refund-command";
export const dynamic="force-dynamic";

/**
 * Fail-closed native transport for the staff booking search
 * (`POST …/pms/{availability|quote}`): the Rust `pms_http` ingress parses
 * the same `{propertyId, input}` body this route validated, and
 * composition re-derives the staff actor, `pms.reservations` permission,
 * workspace scope and history purchase guard from the forwarded cookie.
 * The validated body is forwarded untouched; the configured Holding
 * origin satisfies the native Origin gate. No SQL and no TypeScript
 * fallback: missing or invalid configuration (the same Holding
 * configuration the refund and booking-change transports read) or an
 * unknown Holding is a 503.
 */
const RESERVED_PORTS=new Set([3000,3001,3100,3101,3103,5432,5433,5435,8080]);
const unavailable=(code='NATIVE_PMS_STAFF_BOOKING_SEARCH_UNAVAILABLE'):never=>{
 throw new ApiError(503,code,'The native staff booking search is unavailable.');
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
  return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_CONFIGURATION_INVALID');
 let base:URL;
 try{base=new URL(value.privateBaseUrl);}catch{return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_CONFIGURATION_INVALID');}
 const port=Number(base.port);
 if(base.protocol!=='http:'||!['127.0.0.1','[::1]'].includes(base.hostname)||!base.port||
   RESERVED_PORTS.has(port)||(port>=3200&&port<=3299)||base.username||base.password||
   value.privateBaseUrl!==base.origin)
  return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_CONFIGURATION_INVALID');
 const holdings:Holding[]=[];
 for(const entry of value.holdings as unknown[]){
  if(!record(entry)||!slug(entry.holdingSlug)||!identifier(entry.holdingId)||!text(entry.origin,512))
   return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_CONFIGURATION_INVALID');
  let origin:URL;
  try{origin=new URL(entry.origin);}catch{return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_CONFIGURATION_INVALID');}
  if(origin.protocol!=='https:'||origin.origin!==entry.origin||origin.username||origin.password)
   return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_CONFIGURATION_INVALID');
  holdings.push({origin:entry.origin,holdingSlug:entry.holdingSlug,holdingId:entry.holdingId});
 }
 return {privateBaseUrl:base.origin,timeoutMs:value.timeoutMs,holdings};
}
async function nativeStaffBookingSearch(request:Request,holdingId:string,action:string,body:unknown):Promise<unknown>{
 const raw=process.env[REFUND_CONTEXT_CONFIG_KEY];
 if(raw===undefined)unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_CONFIGURATION_REQUIRED');
 let parsed:unknown;
 try{parsed=JSON.parse(raw as string);}catch{return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_CONFIGURATION_INVALID');}
 const settings=parseSettings(parsed);
 if(!identifier(holdingId))return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_TARGET_UNAVAILABLE');
 const holding=settings.holdings.find(item=>item.holdingId===holdingId);
 if(!holding)return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_TARGET_UNAVAILABLE');
 const url=new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/pms/${encodeURIComponent(action)}`,settings.privateBaseUrl);
 const cookie=request.headers.get('cookie');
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
    ...(cookie?{cookie}:{}),
   },
   body:JSON.stringify(body),
  },settings.timeoutMs);
 }catch{return unavailable();}
 if(response.status===200){
  const payload=await response.json().catch(():unknown=>null);
  if(!record(payload)||!(record(payload.data)||Array.isArray(payload.data)))
   return unavailable('NATIVE_PMS_STAFF_BOOKING_SEARCH_RESPONSE_INVALID');
  return payload.data;
 }
 const payload=await response.json().catch(():unknown=>null);
 const error=record(payload)&&record(payload.error)?payload.error:undefined;
 if(response.status>=400&&response.status<500)
  throw new ApiError(response.status,
   text(error?.code,100)?String(error!.code):'PMS_STAFF_BOOKING_SEARCH_FAILED',
   text(error?.message,300)?String(error!.message):'The native staff booking search was rejected.');
 return unavailable();
}
export async function POST(
  request: Request,
  { params }: { params: Promise<{ holdingSlug: string; action: string }> },
) {
  try {
    if (
      request.headers.get("origin") &&
      request.headers.get("origin") !== requestPublicOrigin(request)
    )
      throw new ApiError(403, "ORIGIN_FORBIDDEN", "Use the ERPX website");
    const { holdingSlug, action } = await params;
    if (action !== "availability" && action !== "quote")
      throw new ApiError(404, "NOT_FOUND", "Not found");
    const actor = await requireWorkContext(holdingSlug),
      v = z
        .object({ propertyId: z.string().min(1), input: z.unknown() })
        .parse(await request.json());
    // Staff availability/quote search is native-only: the Rust owner
    // runs the scoped search/pricing and returns its data here. No
    // TypeScript search fallback remains on this route.
    return Response.json(
      canonicalDestinationLinks({ data: await nativeStaffBookingSearch(request, actor.holdingId, action, { propertyId: v.propertyId, input: v.input }) }),
      { headers: { "Cache-Control": "private, no-store" } },
    );
  } catch (e) {
    return errorResponse(e);
  }
}
