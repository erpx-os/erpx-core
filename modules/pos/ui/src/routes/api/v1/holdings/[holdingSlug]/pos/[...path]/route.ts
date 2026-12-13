import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { adminCompanyHandoff } from "@erpx/platform-runtime-ui/lib/application-origins";
import { z } from 'zod';
import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { holdingResources } from "../../../../../../../../../../../platform/runtime/server/src/public/runtime";
import { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import {posCommand} from '@erpx/pos-server/public/pos-core';
import {finishPosOAuth,oauthUrl} from '@erpx/pos-server/public/pos-stripe';
import {nativePosDayReport} from '@erpx/pos-ui/public/native-pos-workspace';
import { posProductImage,uploadPosProductImage } from "@erpx/pos-server/public/pos-images";
type Context={params:Promise<{holdingSlug:string;path:string[]}>};
export async function POST(request:Request,{params}:Context){
 try{
  if(request.headers.get('origin')!==requestPublicOrigin(request))throw new ApiError(403,'ORIGIN_FORBIDDEN','Use the application origin.');
  const {holdingSlug,path}=await params,actor=await requireWorkContext(holdingSlug),key=request.headers.get('Idempotency-Key');if(!key)throw new ApiError(422,'COMMAND_KEY_REQUIRED','Idempotency-Key is required.');
  if(path.length!==2)throw new ApiError(404,'NOT_FOUND','Unknown POS action.');
  if(path.join('/')==='images/upload')return Response.json(canonicalDestinationLinks({data:await uploadPosProductImage(request,actor)}),{headers:{'Cache-Control':'private, no-store'}});
  const operation=path.join(".");
  if(actor.holdingId==='h004'&&operation==='connection.oauth')throw new ApiError(503,'POS_NATIVE_PROVIDER_REQUIRED','Use native sandbox setup from POS settings.');
  const raw=await request.text(),db=(await holdingResources(actor.holdingId)).write as PostgresDatabase;
  const input=JSON.parse(raw);
  const data=await posCommand(db,actor,operation,input,key);
  if(operation==='connection.oauth')data.url=oauthUrl(String(data.id),holdingSlug,Boolean(data.livemode));
  return Response.json(canonicalDestinationLinks({data}),{headers:{'Cache-Control':'private, no-store'}});
 }catch(error){if(error instanceof z.ZodError)return errorResponse(new ApiError(422,'VALIDATION_FAILED',error.issues[0]?.message??'Invalid input.'));if(error instanceof SyntaxError)return errorResponse(new ApiError(422,'INVALID_JSON','Invalid JSON.'));return errorResponse(error);}
}
export async function GET(request:Request,{params}:Context){
 try{
  const {holdingSlug,path}=await params;
  if(path[0]==='images'&&path.length===2)return posProductImage(await requireWorkContext(holdingSlug),path[1],new URL(request.url).searchParams.get('original')==='1');
  if(path.join('/')==='day/report'){
   const actor=await requireWorkContext(holdingSlug),url=new URL(request.url);
   const query=new URLSearchParams({branch:z.string().min(1).parse(actor.branchId??url.searchParams.get('branch')),date:z.iso.date().parse(url.searchParams.get('date'))});
   const data=await nativePosDayReport(actor,request.headers,query,request.signal);
   return Response.json(canonicalDestinationLinks({data}),{headers:{'Cache-Control':'private, no-store'}});
  }
  if(path.join('/')!=='connect/callback')throw new ApiError(404,'NOT_FOUND','Not found.');
  const actor=await requireWorkContext(holdingSlug),url=new URL(request.url);
  if(actor.holdingId==='h004')throw new ApiError(503,'POS_NATIVE_PROVIDER_REQUIRED','Use native sandbox setup from POS settings.');
  if(url.searchParams.has('error'))throw new ApiError(422,'STRIPE_CONNECT_CANCELLED','Connection was cancelled. Start again from POS settings.');
  await finishPosOAuth(actor,z.string().uuid().parse(url.searchParams.get('state')),z.string().min(1).parse(url.searchParams.get('code')));
  return Response.redirect(adminCompanyHandoff(actor.companyId, `/holdings/${holdingSlug}/settings/stripe`,requestPublicOrigin(request)),303);
 }catch(error){return errorResponse(error);}
}
