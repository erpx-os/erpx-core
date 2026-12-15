import {oasisDemoStagingEnabled} from "@erpx/platform-contracts/holding-hosts";
import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import {commerceEntrypointFacts} from "@erpx/commerce-server/public/entrypoint-facts";
import {commerceEntrypointFinanceFacts} from "@erpx/finance-server/public/commerce-entrypoint-facts";
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import { holdingResources } from "../../../../../../../../../runtime/server/src/public/runtime";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { z } from "zod";
import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError,errorResponse } from "@erpx/platform-runtime-server/public/http";
import {commerceOverview,decideCommerceReturn,completeCommerceReturn,returnDecisionSchema,returnCompleteSchema} from '@erpx/commerce-server/public/commerce';
import {nativeSalesPricingCommand} from '@erpx/sales-ui/public/native-sales-pricing';
import {pricingWorkspace} from "@erpx/sales-server/public/sales-pricing";
import {nativeQueueDeliveryNotification,nativeRetryCustomerNotification,nativeUpdateCustomerNotificationSettings} from "@erpx/sales-ui/public/native-sales-notification-commands";
import {nativeSalesNotificationReconcile,salesNotificationReconciliationInput} from "@erpx/sales-ui/public/native-sales-notification-reconciliation";
type Context={params:Promise<{holdingSlug:string;path:string[]}>};
async function nativePricing(...args:Parameters<typeof nativeSalesPricingCommand>){const data=await nativeSalesPricingCommand(...args);if(data===undefined)throw new ApiError(503,'NATIVE_SALES_PRICING_UNAVAILABLE','The native Sales pricing service is unavailable.');return data;}
async function assertPilotCommercePath(actor:Awaited<ReturnType<typeof requireWorkContext>>,path:string[],input:unknown){
  if(process.env.NODE_ENV!=='production')return;
  const db=(await holdingResources(actor.holdingId)).write;
  const root=path[0];
  if(root==='posting-setup')return assertProductionModuleEnabled(db,actor.companyId,'procurement');
  if(root==='sales-posting-setup')return assertProductionModuleEnabled(db,actor.companyId,'sales');
  if(root==='reorder-policies')return assertProductionModuleEnabled(db,actor.companyId,'inventory');
  if(root==='products'||root==='warehouses')return assertProductionModuleEnabled(db,actor.companyId,'inventory');
  if(root==='pricing'||root==='customer-notifications')return assertProductionModuleEnabled(db,actor.companyId,'sales');
  if(root==='parties'){
    const existing=path[1]?await commerceEntrypointFinanceFacts(db).partyKind(path[1],actor.companyId):null;
    const kind=existing?.kind??(input as {kind?:string})?.kind;
    return assertProductionModuleEnabled(db,actor.companyId,kind==='supplier'?'procurement':'sales');
  }
  let kind:string|undefined;
  if(root==='fulfillments'){
    kind=(await commerceEntrypointFacts(db).fulfillmentKind(path[1],actor.companyId))?.kind;
  }else if(root==='invoices'){
    kind=(await commerceEntrypointFacts(db).invoiceKind(path[1],actor.companyId))?.kind;
  }else if(root==='returns'){
    kind=(await commerceEntrypointFacts(db).returnKind(path[1],actor.companyId))?.kind;
  }
  return assertProductionModuleEnabled(db,actor.companyId,kind==='purchase'?'procurement':'sales');
}
export async function GET(_request:Request,context:Context) {
  if(oasisDemoStagingEnabled(process.env))return errorResponse(new ApiError(404,'NOT_FOUND','Not found.'));
  try{const {holdingSlug,path}=await context.params;if(path[0]==='sales-goods-posting-setup')throw new ApiError(404,'NOT_FOUND','Workflow action not found.');if(path[0]==='sales-posting-setup'){await requireWorkContext(holdingSlug);throw new ApiError(404,'NOT_FOUND','Workflow action not found.');}if(path[0]==='posting-setup'){
    await requireWorkContext(holdingSlug);throw new ApiError(404,'NOT_FOUND','Workflow action not found.');
  }}catch(e){return errorResponse(e);}
  try{const {holdingSlug,path}=await context.params;const actor=await requireWorkContext(holdingSlug);if(path[0]==='orders'&&path[1])throw new ApiError(404,'NOT_FOUND','Workflow action not found.');if(path[0]==='sales-service-products')throw new ApiError(404,'NOT_FOUND','Workflow action not found.');return Response.json(canonicalDestinationLinks({data:path[0]==='pricing'?await pricingWorkspace(actor):await commerceOverview(actor)}),{headers:{"Cache-Control":"private, no-store"}});}catch(e){return errorResponse(e);}
}
export async function POST(request:Request,context:Context) {
  try{
    if(oasisDemoStagingEnabled(process.env))throw new ApiError(404,'NOT_FOUND','Not found.');
    const origin=request.headers.get("origin");if(origin&&origin!==requestPublicOrigin(request))throw new ApiError(403,"ORIGIN_FORBIDDEN","Use the application origin for this action.");
    const {holdingSlug,path:p}=await context.params;const actor=await requireWorkContext(holdingSlug);const key=request.headers.get("Idempotency-Key");if(!key)throw new ApiError(422,"COMMAND_KEY_REQUIRED","Idempotency-Key is required.");
    const input=await request.json();await assertPilotCommercePath(actor,p,input);let data;
    if(p[0]==='pricing'&&p.length===1)data=await nativePricing(actor,'create',null,input,key,request.headers);
    else if(p[0]==='pricing'&&p.length===3&&p[2]==='edit')data=await nativePricing(actor,'update',p[1],input,key,request.headers);
    else if(p[0]==='pricing'&&p.length===2)data=await nativePricing(actor,'decide',p[1],input,key,request.headers);
    else if(p[0]==='fulfillments'&&p[2]==='notify')data=await nativeQueueDeliveryNotification(actor,p[1],input,key,request.headers);
    else if(p[0]==='customer-notifications'&&p[1]==='settings')data=await nativeUpdateCustomerNotificationSettings(actor,input,key,request.headers);
    else if(p[0]==='customer-notifications'&&p[2]==='reconcile')data=await nativeSalesNotificationReconcile(actor,p[1],salesNotificationReconciliationInput(input),key,request.headers);
    else if(p[0]==='customer-notifications'&&p[2]==='retry')data=await nativeRetryCustomerNotification(actor,p[1],input,key,request.headers);
    else if(p[0]==="returns"&&p[2]==="approve")data=await decideCommerceReturn(actor,p[1],"approve",returnDecisionSchema.parse(input),key);
    else if(p[0]==="returns"&&p[2]==="complete")data=await completeCommerceReturn(actor,p[1],returnCompleteSchema.parse(input),key);
    else throw new ApiError(404,"NOT_FOUND","Workflow action not found.");
    return Response.json(canonicalDestinationLinks({data}));
  }catch(e){if(e instanceof z.ZodError)return errorResponse(new ApiError(422,"VALIDATION_FAILED",e.issues[0]?.message??"Invalid input."));if(e instanceof SyntaxError)return errorResponse(new ApiError(422,"INVALID_JSON","Use valid JSON."));return errorResponse(e);}
}
