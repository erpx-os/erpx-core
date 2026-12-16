import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {nativeEmployeeRequestDetailVariant} from '@erpx/records-server/public/native-employee-requests';
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {createPurchaseProgressApplication} from "@erpx/procurement-server/application/request-progress";
import {nativeProcurementReadAll,nativeProcurementReadFirst} from "./native-procurement-read";
import type {ProgressRow,PurchaseProgressRequest} from "@erpx/procurement-server/domain/request-progress";
async function facts(db:SqlDatabase,actor:WorkContext,request:PurchaseProgressRequest){
  const rfqs = (await nativeProcurementReadAll<ProgressRow>('procurement_rd_progress_request_rfqs',[request.id,actor.companyId],db)).results;
  const orders=(await nativeProcurementReadAll<ProgressRow>('procurement_rd_progress_orders',[actor.companyId,request.purchase_order_id,request.id],db)).results;
  const quantities=await nativeProcurementReadFirst<ProgressRow>('procurement_rd_progress_quantities',[actor.companyId,request.purchase_order_id,request.id],db);
  const receipts=await nativeProcurementReadFirst<ProgressRow>('procurement_rd_progress_receipts',[actor.companyId,request.purchase_order_id,request.id],db);
  const bills=await nativeProcurementReadFirst<ProgressRow>('procurement_rd_progress_bills',[actor.companyId,request.purchase_order_id,request.id,actor.companyId,request.purchase_order_id,request.id],db);
  const payments=await nativeProcurementReadFirst<ProgressRow>('procurement_rd_progress_payments',[actor.companyId,request.purchase_order_id,request.id],db);
  const allocations=(await nativeProcurementReadAll<ProgressRow>('procurement_rd_request_allocations',[request.id],db)).results;
 return {rfqs,orders,quantities,receipts,bills,payments,allocations};
}
export async function purchaseRequestProgress(db:SqlDatabase,actor:WorkContext,requestId:string,cookie:string|null=null){
 const application=createPurchaseProgressApplication({canPurchase:hasPermission(actor,"commerce.read"),canFinance:hasPermission(actor,"finance.read"),request:async(id)=>(await nativeEmployeeRequestDetailVariant(actor,id,cookie,{includeEvidence:false})).request as unknown as PurchaseProgressRequest,facts:(request)=>facts(db,actor,request)});
 try{return await application(requestId);}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}
}
