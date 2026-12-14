import {followupProjectionScope,followupPurchasedAccess,requireFollowupPurchasedRead,filterFollowupPurchasedWork} from '@erpx/sales-server/adapters/followup-purchases';
import {nativeSalesReadRows} from './native-sales-read';
import 'server-only';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {getOrder} from '@erpx/commerce-server/public/commerce-order-read';
import {type Row} from '@erpx/commerce-server/public/commerce';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";

import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {createFollowupApplication,type FollowupRepository} from '@erpx/sales-server/application/followups';
/**
 * Retained customer follow-up read projections. Create/reassign/complete/cancel
 * are native-owned (`customer_followups_router`); this module keeps only the
 * workspace/detail/evidence/Work reads consumed by presenters, Work projection,
 * notifications and executive evidence.
 */
const args=(a:WorkContext)=>[a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId];
/** Owner-local list read: the axum `read-execute` registry owns the exact composed
 * statement for each purchase-scope variant. followupProjectionScope still runs
 * first (shadow-mode purchased-access read and enforced bind tuple unchanged);
 * its empty args select the TRUE variant, otherwise commerce.read selects
 * read/deny exactly as the scope helper does. Only bounded identities cross.
 * The adapter pages the pool read 500 rows at a time on the (due_date,id)
 * cursor (first page '' sentinels) until a short page, preserving the
 * complete-set contract for workspace rows and work items. */
async function list(db:SqlDatabase,a:WorkContext,id?:string,orderId?:string){const purchase=await followupProjectionScope(db,a,'c'),kind=purchase.args.length?(hasPermission(a,'commerce.read')?'sales_rd_followup_list_purchase_read':'sales_rd_followup_list_purchase_deny'):'sales_rd_followup_list_true',binds=[...args(a),...purchase.args,id??null,id??null,orderId??null,orderId??null],rows:Row[]=[];let due='',cursor='';for(;;){const page=await nativeSalesReadRows<Row>(kind,[...binds,due,due,cursor,500]);rows.push(...page);if(page.length<500)return rows;const last=page[page.length-1]!;due=String(last.due_date);cursor=String(last.id);}}

/** Owner-local recipient read: the axum `read-execute` registry owns the exact
 * statement; the adapter pages it 500 rows at a time on the
 * (legal_name,owner_id) cursor (first page '' sentinels) until a short page,
 * preserving the complete-set contract. Callers open their own autocommit
 * handle and write nothing on it before this read, so pool execution observes
 * the same committed state. No TypeScript SQL mirror remains. */
async function recipients(a:WorkContext,orderId:string){const binds=[a.companyId,a.companyId,orderId,...args(a)],rows:{id:string;name:string}[]=[];let name='',owner='';for(;;){const page=await nativeSalesReadRows<{id:string;name:string}>('sales_rd_followup_recipients',[...binds,name,owner,500]);rows.push(...page);if(page.length<500)return rows;const last=page[page.length-1]!;name=String(last.name);owner=String(last.id);}}
/** Owner-local history read: the axum `read-execute` registry owns the exact
 * statement; the adapter pages it 500 rows at a time on the version cursor
 * (first page null guard) until a short page, preserving the complete
 * history in version-DESC order. */
async function eventHistory(id:string){const rows:Row[]=[];let guard:string|null=null,version=0;for(;;){const page=await nativeSalesReadRows<Row>('sales_rd_followup_events',[id,guard,version,500]);rows.push(...page);if(page.length<500)return rows;guard='1';version=Number(page[page.length-1]!.version);}}
function application(a:WorkContext,provided?:SqlDatabase){let resource:Promise<SqlDatabase>|null=provided?Promise.resolve(provided):null;const database=()=>resource??=holdingResources(a.holdingId).then(x=>x.write);return createFollowupApplication({actorId:a.userId,canRead:hasPermission(a,'commerce.read'),canSell:hasPermission(a,'commerce.sales'),canManage:hasPermission(a,'commerce.approve'),authorize:permission=>{requirePermission(a,permission);},clock:{now:()=>Date.now()},repository:async()=>repository(await database(),a)});}
function repository(write:SqlDatabase,a:WorkContext):FollowupRepository{return {
 rows:(id,orderId)=>list(write,a,id,orderId),
 /** Owner-local evidence read: the native owner executes the registered
  * statement (read-execute, LIMIT 1) for each purchase-scope variant (same
  * selection and binds as `list`). Callers open their own autocommit handle
  * and write nothing on it before this read (the executive evidence caller
  * records its audit access via native HTTP only after this row returns),
  * so pool execution observes the same committed state. */
 async evidence(id,from,to,beforeDate){const purchase=await followupProjectionScope(write,a,'c'),kind=purchase.args.length?(hasPermission(a,'commerce.read')?'sales_rd_followup_evidence_purchase_read':'sales_rd_followup_evidence_purchase_deny'):'sales_rd_followup_evidence_true';return (await nativeSalesReadRows<Row>(kind,[...args(a),...purchase.args,id,from,to,beforeDate]))[0]??null;},
 recipients:orderId=>recipients(a,orderId),history:eventHistory,order:async id=>(await getOrder(a,id,write)).order,
 };}
async function translated<Result>(action:()=>Promise<Result>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export function getCustomerFollowup(a:WorkContext,id:string){return translated(async()=>{const db=(await holdingResources(a.holdingId)).write;await requireFollowupPurchasedRead(db,a,{kind:'followup',id});return application(a,db).get(id);});}
export function customerFollowupEvidenceRow(a:WorkContext,id:string,from:string,to:string,beforeDate:string,provided?:SqlDatabase){return translated(async()=>{const db=provided??(await holdingResources(a.holdingId)).write;await requireFollowupPurchasedRead(db,a,{kind:'followup',id});return application(a,db).evidence(id,from,to,beforeDate);});}
export function customerFollowupWorkspace(a:WorkContext,orderId?:string){return translated(async()=>{const db=(await holdingResources(a.holdingId)).write,purchase=await requireFollowupPurchasedRead(db,a,orderId?{kind:'order',id:orderId}:undefined),view=await application(a,db).workspace(orderId);return {...view,...(purchase?{purchase,canCreate:view.canCreate&&purchase.newWork}: {})};});}
export function customerFollowupDetail(a:WorkContext,id:string){return translated(async()=>{const db=(await holdingResources(a.holdingId)).write,purchase=await requireFollowupPurchasedRead(db,a,{kind:'followup',id}),view=await application(a,db).detail(id);return {...view,...(purchase?{purchase}: {})};});}
export function customerFollowupWork(a:WorkContext){return translated(async()=>{if(!hasPermission(a,'commerce.read'))return [];const db=(await holdingResources(a.holdingId)).write,purchase=await followupPurchasedAccess(db,a);if(purchase&&!purchase.history)return [];return filterFollowupPurchasedWork(db,a,await application(a,db).work());});}
