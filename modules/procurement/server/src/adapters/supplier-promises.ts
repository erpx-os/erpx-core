import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {nativeProcurementReadAll,nativeProcurementReadFirst} from "./native-procurement-read";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {createSupplierPromiseApplication,type SupplierPromisePorts} from "@erpx/procurement-server/application/supplier-promises";
import type {PromiseRow as Row} from "@erpx/procurement-server/domain/supplier-promises";
import {procurementPurchaseAccess,requireProcurementPurchasedRead} from "@erpx/procurement-server/adapters/purchases";
function scopeArgs(a:WorkContext){return [a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId];}
/**
 * Reads only. The supplier-promise mutation executes solely in the native
 * Rust command route (`supplier_promise_command_http`, POST on
 * `/supplier-promises/{order_id}`), which owns the SQL, purchase-version CAS,
 * receipt, audit event and outbox in one caller transaction. The retired
 * TypeScript write path and its `recordSupplierPromise` export are deleted:
 * zero prod consumers remained (the Next route is gone; native is sole
 * handler). No TypeScript writer may run as a fallback.
 */
function application(a:WorkContext,provided?:SqlDatabase){
 let resource:Promise<SqlDatabase>|null=null;const database=()=>provided?Promise.resolve(provided):resource??=holdingResources(a.holdingId).then(x=>x.write);
 const ports:SupplierPromisePorts={canRead:hasPermission(a,"commerce.read"),canPurchase:hasPermission(a,"commerce.purchase"),
 async authorizeRead(){requirePermission(a,"commerce.read");},
 order:async(id)=>nativeProcurementReadFirst<Row>('procurement_rd_promise_order',[id,...scopeArgs(a)],await database()),
 detail:async(id)=>{const write=await database();const [lines,history,schedule]=await Promise.all([
 nativeProcurementReadAll<Row>('procurement_rd_promise_detail_lines',[id],write),
 nativeProcurementReadAll<Row>('procurement_rd_promise_history_by_order',[id],write),
 nativeProcurementReadAll<Row>('procurement_rd_promise_schedule_by_order',[id],write)]);
 const open=(await nativeProcurementReadAll<Row>('procurement_rd_open_promise_lines_by_order',[id],write)).results;
return {lines:lines.results,history:history.results,schedule:schedule.results,open};},
 workRows:async()=>(await nativeProcurementReadAll<Row>('procurement_rd_promise_work_rows',scopeArgs(a),await database())).results,
};return createSupplierPromiseApplication(ports);
}
async function invoke<T>(call:()=>Promise<T>):Promise<T>{try{return await call();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
async function readPurchase(a:WorkContext){return requireProcurementPurchasedRead((await holdingResources(a.holdingId)).write,a);}
export const getSupplierPromiseOrder=(a:WorkContext,id:string)=>invoke(async()=>{await readPurchase(a);return application(a).order(id);});
export const supplierPromiseDetail=(a:WorkContext,id:string)=>invoke(async()=>{const access=await readPurchase(a),data=await application(a).detail(id);return {...data,canRecord:data.canRecord&&(access?.settleExisting??true),purchase:access?{newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision}:undefined};});
export const supplierPromiseWork=(a:WorkContext)=>invoke(async()=>{if(!hasPermission(a,"commerce.read"))return [];const access=await procurementPurchaseAccess((await holdingResources(a.holdingId)).write,a);if(access&&!access.history)return [];const items=await application(a).work();return access&&!access.settleExisting?items.map(item=>({...item,canAct:false,queue:"waiting" as const})):items;});
