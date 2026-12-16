import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from '@erpx/commerce-server/public/commerce';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {customerAuthorityCandidates} from "@erpx/finance-server/public/customer-authority-changes";
import {createCustomerDuplicateApplication,type DuplicateRepository} from "@erpx/customer-authority-server/application/duplicates";
import {nativeOwnerReadAll} from './native-owner-read';
/**
 * Retained duplicate review read projections only. The review/merge commands
 * are native-owned (`CustomerDuplicateHttpCommand::Change`) and reached through
 * the mounted duplicate router; no TypeScript command transport remains.
 */
function ports(a:WorkContext) { return {actorId:a.userId,companyScope:!a.branchId&&!a.departmentId,require:(permission:"commerce.read"|"commerce.sales"|"commerce.approve")=>requirePermission(a,permission),canApprove:()=>hasPermission(a,'commerce.approve'),canSales:()=>hasPermission(a,'commerce.sales'),canRead:()=>hasPermission(a,'commerce.read'),clock:{now:()=>Date.now()},error:(status:number,code:string,message:string)=>new ApiError(status,code,message)}; }
function repository(a:WorkContext,write:SqlDatabase):DuplicateRepository{return {
 rows:async()=>(await nativeOwnerReadAll<Row>('customer_authority_rd_duplicate_review_rows',[a.userId,a.companyId],write,a.holdingSlug)).results,
 customers:()=>customerAuthorityCandidates(write,a.companyId,'duplicates'),history:async id=>(await nativeOwnerReadAll<Row>('customer_authority_rd_duplicate_review_history',[id],write,a.holdingSlug)).results,
 };}
function application(a:WorkContext){return createCustomerDuplicateApplication({...ports(a),repository:async()=>repository(a,(await holdingResources(a.holdingId)).write)});}
export function customerDuplicateWorkspace(a:WorkContext){return application(a).customerDuplicateWorkspace();}
export function customerDuplicateDetail(a:WorkContext,id:string){return application(a).customerDuplicateDetail(id);}
export function customerDuplicateWork(a:WorkContext){return application(a).customerDuplicateWork();}
