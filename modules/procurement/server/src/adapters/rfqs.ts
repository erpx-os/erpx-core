import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeProcurementStatement } from '@erpx/procurement-ui/public/native/native-procurement-command';
import {samePerson} from "@erpx/platform-contracts/iam";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeProcurementCommit} from "./native-procurement-commit";
import {requestQuotationSource,nativeRecordsGuard} from '@erpx/records-server/public/employee-requests';
import {serviceAuthoritySnapshot} from "@erpx/support-server/public/service-access";
import {prepareAttachmentBinding} from "@erpx/files-server/public/attachments/service";
import {nativeRfqNotification} from "./native-rfq-notification";
import {nativeProcurementReadAll,nativeProcurementReadFirst,nativeProcurementGuard} from "./native-procurement-read";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {createRfqApplication,type RfqPorts,type RfqMutation} from "@erpx/procurement-server/application/rfqs";
import type {RfqRow as Row,RfqOrderInput} from "@erpx/procurement-server/domain/rfqs";
import {rfqActionSchema} from "@erpx/procurement-server/domain/rfqs";
import {procurementPurchaseAccess,requireProcurementPurchasedRead,withProcurementPurchasedCommand,prepareRfqPurchaseHandoff} from "@erpx/procurement-server/adapters/purchases";
type Evidence=Awaited<ReturnType<typeof prepareAttachmentBinding>>;
type Authority=SqlStatement[];
const args=(a:WorkContext)=>[a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId];
function guard(db:SqlDatabase,a:WorkContext,r:Row,key:string,version:number){return nativeProcurementGuard(db,key,'rfq-version','procurement_rd_rfq_version_guard',[r.id,version,r.status,...args(a)]);}
function event(db:SqlDatabase,a:WorkContext,id:string,key:string,version:number,action:string,evidence:string,offer:string|null,now:number){return nativeProcurementStatement('procurement_stmt_11', { now: Date.now() }).bind(`rfq-event-${key}`,id,version,action,a.userId,evidence,offer,now);}
function application(a:WorkContext,provided?:SqlDatabase){
 let resource:Promise<SqlDatabase>|null=null;const database=()=>provided?Promise.resolve(provided):resource??=holdingResources(a.holdingId).then(x=>x.write);
 const ports:RfqPorts<Evidence,Authority,SqlStatement>={clock:{now:()=>Date.now()},canRead:hasPermission(a,'commerce.read'),canPurchase:hasPermission(a,'commerce.purchase'),canApprove:hasPermission(a,'commerce.approve'),samePerson:(id)=>samePerson(a,id),
 async authorizeRead(){requirePermission(a,'commerce.read');},async authorizePurchase(){requirePermission(a,'commerce.purchase');},async authorizeApprove(){requirePermission(a,'commerce.approve');},
 replay:async(key,operation,id,input)=>replayCommand(await database(),a,key,operation,id,input),
 rfq:async(id)=>nativeProcurementReadFirst<Row>('procurement_rd_rfq_scoped_detail',[id,...args(a)],await database()),
 detail:async(id)=>{const write=await database();const [lines,offers,offerLines,events]=await Promise.all([
 nativeProcurementReadAll<Row>('procurement_rd_rfq_detail_lines',[id],write),
 nativeProcurementReadAll<Row>('procurement_rd_rfq_offers',[id],write),
 nativeProcurementReadAll<Row>('procurement_rd_rfq_offer_lines',[id],write),
 nativeProcurementReadAll<Row>('procurement_rd_rfq_detail_events',[id],write)]);return {lines:lines.results,offers:offers.results,offerLines:offerLines.results,events:events.results};},
 workspace:async()=>{const write=await database();const [rfqs,products,warehouses,suppliers,config]=await Promise.all([
 nativeProcurementReadAll<Row>('procurement_rd_rfq_scoped_list',args(a),write),
 nativeProcurementReadAll<Row>('procurement_rd_rfq_active_products',[a.companyId],write),
 nativeProcurementReadAll<Row>('procurement_rd_rfq_active_warehouses',[a.companyId,a.branchId,a.branchId],write),
 nativeProcurementReadAll<Row>('procurement_rd_rfq_active_suppliers',[a.companyId],write),
 nativeProcurementReadFirst<Row>('procurement_rd_rfq_currency',[a.companyId],write)]);return {rfqs:rfqs.results,products:products.results,warehouses:warehouses.results,suppliers:suppliers.results,currency:String(config?.currency??'')};},
 sourceState:async(id)=>nativeProcurementReadFirst<Row>('procurement_rd_rfq_source_state',[id,a.companyId],await database()),
 quotationSource:async(id)=>requestQuotationSource(await database(),a,id),currentQuotationSource:async(id)=>{try{return await requestQuotationSource(await database(),a,id);}catch(error){if(error instanceof ApiError&&[403,404,409].includes(error.status))return null;throw error;}},
 configuration:async()=>nativeProcurementReadFirst<Row>('procurement_rd_rfq_currency',[a.companyId],await database()),
 warehouse:async(id)=>nativeProcurementReadFirst<Row>('procurement_rd_rfq_warehouse',[id,a.companyId,a.branchId,a.branchId],await database()),
 product:async(id)=>nativeProcurementReadFirst<Row>('procurement_rd_rfq_product',[id,a.companyId],await database()),
 supplier:async(id,currency)=>nativeProcurementReadFirst<Row>('procurement_rd_rfq_supplier',[id,a.companyId,currency],await database()),
 prepareSource:async(source,key)=>{const write=await database(),snapshot=await serviceAuthoritySnapshot(write,a.companyId),request=source.request;return [...snapshot(key),nativeRecordsGuard(write,request.company_id,'records_guard_employee_request_version',key,'request-version',[request.id,request.company_id,request.version,request.state,request.evidence_version])];},
 prepareEvidence:async(id,offer,input,key)=>prepareAttachmentBinding(await database(),a,{attachmentSetIds:input.attachmentSetIds,bindingContract:{targetType:'procurement_rfq',bindingType:'procurement_rfq_offer',contexts:[{purposeKey:'supplier_quotation',componentKind:'action',componentRef:'supplier-offer'}]},targetId:id,expectedTargetVersion:input.expectedVersion,commandId:key,bindingId:offer}),
 commit:async(m,result)=>commit(await database(),a,m,result),
 linkedRfq:async(id)=>nativeProcurementReadFirst<Row>('procurement_rd_rfq_by_order',[id,a.companyId],await database()),
 stageHandoff:async(h)=>{const db=await database(),r=h.detail.rfq;
 await prepareRfqPurchaseHandoff(db,a,String(r.id),h.orderId,h.key,h.editing);
 const sourceGuard=r.request_id?[nativeProcurementGuard(db,h.key,'rfq-source-evidence','procurement_rd_rfq_handoff_request_evidence_guard',[h.orderId,r.id,r.request_id,a.companyId,r.request_evidence_version,r.request_items_json])]:[];
 const currencyGuard=nativeProcurementGuard(db,h.key,'rfq-currency','procurement_rd_rfq_currency_guard',[a.companyId,r.currency]);
 if(h.editing)return [currencyGuard,...sourceGuard,guard(db,a,r,h.key,Number(r.version))];
 return [currencyGuard,...sourceGuard,guard(db,a,r,h.key,h.order.rfqVersion??0),nativeProcurementStatement('procurement_stmt_12', { now: Date.now() }).bind(h.orderId,h.now,r.id),event(db,a,String(r.id),h.key,Number(r.version)+1,'order-created',`Draft purchase order ${h.orderId} created; normal PO approval still required.`,String(h.selected.id),h.now),await nativeRfqNotification(db,a,String(r.id),h.key)];},
 workRows:async()=>(await nativeProcurementReadAll<Row>('procurement_rd_rfq_work_rows',args(a),await database())).results,};return createRfqApplication(ports);
}
async function commit<Result>(write:SqlDatabase,a:WorkContext,m:RfqMutation<Evidence,Authority>,result:Result):Promise<Result>{
 const {key,operation,id,input,now}=m;
 let steps:SqlStatement[];let branchId:string,departmentId:string|null,version:number;
 if(m.kind==='create'){
 const {source,warehouse,config}=m;version=1;branchId=String(warehouse.branch_id);departmentId=source?.request.department_id??a.departmentId;
 steps=[nativeProcurementStatement('procurement_stmt_13', { now: Date.now() }).bind(id,a.companyId,warehouse.branch_id,departmentId,m.input.warehouseId,config.currency,m.input.title,m.input.demandEvidence,m.input.neededDate,a.userId,now,now,source?.request.id??null,source?.request.version??null,source?.request.evidence_version??null,source?.request.items_json??null),nativeProcurementGuard(write,key,'warehouse','procurement_rd_rfq_warehouse_guard',[warehouse.id,a.companyId,warehouse.version]),...(m.authority??[])];
 for(const d of m.demands)steps.push(nativeProcurementGuard(write,key,`product-${d.ordinal}`,'procurement_rd_rfq_product_guard',[d.product.id,a.companyId,d.product.version]),nativeProcurementStatement('procurement_stmt_14', { now: Date.now() }).bind(`${id}-${d.ordinal}`,id,d.product.id,d.product.name,d.product.unit,d.quantityMilli,d.ordinal,d.mapping?.ordinal??null,d.mapping?.requestMilli??null,d.mapping?.requestUnit??null,d.mapping?.factorMilli??null));
 steps.push(event(write,a,id,key,1,'create',m.input.demandEvidence,null,now),await nativeRfqNotification(write,a,id,key));
 }else{
 const r=m.rfq;version=m.input.expectedVersion+1;branchId=String(r.branch_id);departmentId=r.department_id?String(r.department_id):null;
 steps=[guard(write,a,r,key,m.input.expectedVersion)];
 if(r.request_id&&m.input.action!=='cancel')steps.push(nativeProcurementGuard(write,key,'rfq-request-approval','procurement_rd_rfq_request_approval_guard',[r.request_id,a.companyId,r.request_evidence_version,r.request_items_json]));
 if(m.kind==='offer'){
 const offer=`rfq-offer-${key}`,supplier=m.offer.supplier;
 steps.push(...(m.evidenceBinding?.guards??[]),nativeProcurementGuard(write,key,'supplier','procurement_rd_rfq_supplier_guard',[supplier.id,a.companyId,supplier.version,r.currency]),nativeProcurementStatement('procurement_stmt_15', { now: Date.now() }).bind(offer,id,m.input.supplierId,m.input.expectedVersion,m.input.reference,m.input.evidence,m.input.arrivalDate,m.input.validUntil,r.currency,m.offer.subtotal,m.offer.tax,a.userId,now));
 for(const l of m.offer.lines)steps.push(nativeProcurementStatement('procurement_stmt_16', { now: Date.now() }).bind(`${offer}-${l.i}`,offer,l.l.lineId,l.price,l.l.taxBps,l.subtotal,l.tax));
 steps.push(...(m.evidenceBinding?.steps??[]));
 }else if(m.input.action==='submit')steps.push(nativeProcurementStatement('procurement_stmt_17', { now: Date.now() }).bind(m.offerId,m.input.reason,a.userId,id));
 else if(m.input.action==='approve')steps.push(nativeProcurementStatement('procurement_stmt_18', { now: Date.now() }).bind(a.userId,id));
 else if(m.input.action==='return')steps.push(nativeProcurementStatement('procurement_stmt_19', { now: Date.now() }).bind(id));
 steps.push(nativeProcurementStatement('procurement_stmt_20', { now: Date.now() }).bind(m.status,now,id),event(write,a,id,key,version,m.input.action,m.evidence,m.offerId,now),await nativeRfqNotification(write,a,id,key));
 }
 try{return await nativeProcurementCommit(write,a,key,operation,input,id,version,result,steps,{companyId:a.companyId,branchId,departmentId});}catch(error){if(m.kind==='create'&&String(error).includes('RFQ_REQUEST_OVERALLOCATED'))throw new ApiError(409,'RFQ_REQUEST_OVERALLOCATED','Another quotation request allocated this demand. Refresh and use only the remaining approved quantity.');throw error;}
}
async function invoke<T>(call:()=>Promise<T>):Promise<T>{try{return await call();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
async function readPurchase(a:WorkContext){const database=(await holdingResources(a.holdingId)).write;return requireProcurementPurchasedRead(database,a);}
const purchaseControls=(access:Awaited<ReturnType<typeof procurementPurchaseAccess>>)=>access?{newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision}:undefined;
export const getRfq=(a:WorkContext,id:string)=>invoke(async()=>{await readPurchase(a);return application(a).get(id);});
export const rfqWorkspace=(a:WorkContext)=>invoke(async()=>{const access=await readPurchase(a),data=await application(a).workspace();return {...data,canPrepare:data.canPrepare&&(access?.newWork??true),purchase:purchaseControls(access)};});
export const rfqDetail=(a:WorkContext,id:string)=>invoke(async()=>{const access=await readPurchase(a),data=await application(a).detail(id);return {...data,canPrepare:data.canPrepare&&(access?.newWork??true),canApprove:data.canApprove&&(access?.newWork??true),canCancel:data.canPrepare&&(access?.settleExisting??true)&&["collecting","review","approved"].includes(String(data.rfq.status))&&(data.rfq.status!=="approved"||hasPermission(a,"commerce.approve")&&!samePerson(a,data.rfq.created_by)),purchase:purchaseControls(access)};});
export const createRfq=(a:WorkContext,raw:unknown,key:string)=>invoke(()=>withProcurementPurchasedCommand(a,{key,operation:"procurement.rfq.create",target:{kind:"rfq",id:`rfq-${key}`},creating:true,purpose:"new-work",permissions:["commerce.purchase"]},database=>application(a,database).create(raw,key)));
export const actRfq=(a:WorkContext,id:string,raw:unknown,key:string)=>invoke(()=>{const input=rfqActionSchema.parse(raw);return withProcurementPurchasedCommand(a,{key,operation:`procurement.rfq.${input.action}`,target:{kind:"rfq",id},purpose:input.action==="cancel"?"settle-existing":"new-work",permissions:["commerce.read","commerce.purchase",...(["approve","return"].includes(input.action)?["commerce.approve"]:[])]},database=>application(a,database).act(id,raw,key));});
export const prepareRfqOrderHandoff=(db:SqlDatabase,a:WorkContext,input:RfqOrderInput,orderId:string,key:string,editing:boolean)=>invoke(()=>application(a,db).handoff(input,orderId,key,editing));
export const rfqWork=(a:WorkContext)=>invoke(async()=>{if(!hasPermission(a,"commerce.read"))return [];const database=(await holdingResources(a.holdingId)).write,access=await procurementPurchaseAccess(database,a);if(access&&!access.history)return [];const items=await application(a).work();return access&&!access.newWork?items.map(item=>({...item,canAct:false,queue:"waiting" as const})):items;});
