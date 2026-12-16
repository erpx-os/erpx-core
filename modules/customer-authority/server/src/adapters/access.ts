import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from '@erpx/commerce-server/public/commerce';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {createCustomerAccessApplication,type AccessRepository} from "@erpx/customer-authority-server/application/access";
import {nativeOwnerReadAll,nativeOwnerReadFirst} from './native-owner-read';
import {requireCustomerAccessPurchasedRead,customerAccessPurchaseControls} from '@erpx/customer-authority-server/adapters/portal-purchases';
/**
 * Retained read projections only. The customer access request/change commands
 * are native-owned (`CustomerAccessHttpCommand::Request|Change`); this module
 * keeps the bounded binding/work reads consumed by presenters,
 * Work projection and staff notifications until their native read survives.
 */
const args=(a:WorkContext)=>[a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId];
function ports(a:WorkContext) { return {actorId:a.userId,companyScope:!a.branchId&&!a.departmentId,require:(permission:"commerce.read"|"commerce.sales"|"commerce.approve")=>requirePermission(a,permission),canApprove:()=>hasPermission(a,'commerce.approve'),canSales:()=>hasPermission(a,'commerce.sales'),canRead:()=>hasPermission(a,'commerce.read'),clock:{now:()=>Date.now()},error:(status:number,code:string,message:string)=>new ApiError(status,code,message)}; }
function repository(a:WorkContext,write:SqlDatabase):AccessRepository { return {
 binding:id=>nativeOwnerReadFirst<Row>('customer_authority_rd_access_binding',[a.userId,id,...args(a)],write,a.holdingSlug),
 rows:async()=> (await nativeOwnerReadAll<Row>('customer_authority_rd_access_rows',[a.userId,...args(a)],write,a.holdingSlug)).results,
 sources:async()=> (await nativeOwnerReadAll<Row>('customer_authority_rd_access_sources',args(a),write,a.holdingSlug)).results,
 }; }
function application(a:WorkContext,write?:SqlDatabase) { return createCustomerAccessApplication({...ports(a),repository:async()=>repository(a,write??(await holdingResources(a.holdingId)).write)}); }
export async function customerAccessBinding(a:WorkContext,id:string){requirePermission(a,'commerce.read');requirePermission(a,'commerce.sales');const write=(await holdingResources(a.holdingId)).write;await requireCustomerAccessPurchasedRead(write,a,id);const [row,identity]=await Promise.all([application(a,write).customerAccessBinding(id),nativeOwnerReadAll<Row>('customer_authority_rd_access_identities',[id],write,a.holdingSlug).then(result=>result.results[0])]),purchase=await customerAccessPurchaseControls(write,a);return {...row,canInvite:Boolean(row.canInvite&&!identity),...(purchase?{canReview:row.canReview&&purchase.newWork,canReject:row.canReview&&purchase.settleExisting,canRevoke:row.canRevoke&&purchase.settleExisting}: {})};}
export async function customerAccessWork(a:WorkContext){if(!hasPermission(a,'commerce.sales')||!hasPermission(a,'commerce.read'))return [];const write=(await holdingResources(a.holdingId)).write,purchase=await customerAccessPurchaseControls(write,a).catch(error=>{if(error instanceof ApiError&&error.status===403)return {newWork:false,settleExisting:false,history:false,revision:'unavailable'};throw error;});if(purchase&&!purchase.history)return [];const items=await application(a,write).customerAccessWork();return purchase&&!purchase.newWork?items.map(item=>({...item,canAct:false,queue:item.queue==='completed'?'completed' as const:'waiting' as const,relationships:(item.relationships??[]).filter(value=>value!=='approval')})):items;}
