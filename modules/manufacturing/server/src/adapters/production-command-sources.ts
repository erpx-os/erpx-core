import type {SqlDatabase,SqlResult} from '@erpx/platform-runtime-server/public/runtime/types';import type {Row} from '@erpx/commerce-server/public/commerce';import {ownerWrite} from '@erpx/manufacturing-server/adapters/native-owner-write';
import {nativeManufacturingReadAll,nativeManufacturingReadFirst,nativeManufacturingGuard,nativeManufacturingLockEffect} from './native-manufacturing-read';

/** A null specification id binds SQL NULL on the live unit and matches no row;
 * the native plan requires a specification id, so fail with the same empty
 * projection instead of planning an invalid scope. No SQL is emitted here. */
const emptyRows = <T>():SqlResult<T> => ({results:[],success:true,meta:{changes:0,duration:0}});

export function productionCommandSources(db:SqlDatabase){
  /** One owner-local assertion per identical guard family keeps the caller
   * unit's atomic witness, bind order and SQL text unchanged while removing
   * the duplicated TypeScript call sites. */
  const completedRoutingGuard=(key:string,value:"completed-routing" | "routing-sequence",specificationId:string,orderId:string,ordinal?:number)=>ordinal===undefined
    ? nativeManufacturingGuard(db,key,value,'guard-completed-routing',{specificationId,orderId})
    : nativeManufacturingGuard(db,key,value,'guard-routing-sequence',{specificationId,orderId,ordinal});
  const latestReportActor=(id:string)=>nativeManufacturingReadFirst<string>('report-actor-latest',{orderId:id},db);
  return {async specification(value:(string | number)[],v:number|undefined){return v!==undefined
    ? nativeManufacturingReadFirst<Row>('specification-version',{id:String(value[0]),companyId:String(value[1]),version:v},db)
    : nativeManufacturingReadFirst<Row>('specification',{id:String(value[0]),companyId:String(value[1])},db);},
async specifications(companyId:string){return nativeManufacturingReadAll<Row>('specifications',{companyId},db);},
async orders(companyId:string,branchId:string | null,_branchId2:string | null){return nativeManufacturingReadAll<Row>('orders',{companyId,branchId:branchId ?? undefined},db);},
async accountingProfiles(companyId:string){return nativeManufacturingReadAll<Row>('accounting-profiles',{companyId},db);},
async specificationLines(specificationId:string){return nativeManufacturingReadAll<Row>('specification-lines',{specificationId},db);},
guardScenarioSpecification(key:string,value:"specification-source",specificationId:string,companyId:string,specificationVersion:number){return nativeManufacturingGuard(db,key,value,'guard-approved-specification',{id:specificationId,companyId,version:specificationVersion});},
guardRecommendationSpecification(key:string,value:"specification-source",value2:string,companyId:string,value3:number){return nativeManufacturingGuard(db,key,value,'guard-approved-specification',{id:value2,companyId,version:value3});},
 prepareManufacturingOrder(orderId:string,companyId:string,branch_id:string | number | null,warehouse_id:string | number | null,id:string,specification_id:string | number | null,specification_version:string | number | null,recommended_quantity_milli:string | number | null,userId:string,now:number,now2:number){return ownerWrite('order.create',[orderId,companyId,branch_id,warehouse_id,id,specification_id,specification_version,recommended_quantity_milli,userId,now,now2],String(orderId));},
 prepareManufacturingReleaseEvent(value:string,orderId:string,userId:string,reason:string,now:number){return ownerWrite('order.release-event',[value,orderId,userId,reason,now],String(orderId));},
async scopedOrder(id:string,companyId:string,branchId:string | null,_branchId2:string | null){return nativeManufacturingReadFirst<Row>('scoped-order',{id,companyId,branchId:branchId ?? undefined},db);},
async orderSpecificationLines(specification_id:string | number | null){return specification_id==null
        ? emptyRows<Row>()
        : nativeManufacturingReadAll<Row>('order-specification-lines',{specificationId:String(specification_id)},db);},
lockOrder(id:string){return nativeManufacturingLockEffect('manufacturing_lock_order',[id],db);},
guardOrderVersion(key:string,value:"order",id:string,expectedVersion:number,status:string | number | null){return nativeManufacturingGuard(db,key,value,'guard-order-version',{id,version:expectedVersion,status:status==null?undefined:String(status)});},
 prepareMaterialReservation(value:string,id:string,warehouse_id:string | number | null,product_id:string | number | null,required:number,expiresAt:number,userId:string,now:number){return ownerWrite('order.reservation',[value,id,warehouse_id,product_id,required,expiresAt,userId,now],String(id));},
async materialReservation(id:string,product_id:string | number | null){return product_id==null
          ? null
          : nativeManufacturingReadFirst<Row>('material-reservation',{orderId:id,productId:String(product_id)},db);},
guardCurrentMaterialReservation(key:string,value:string,id:string | number | null,now:number){return nativeManufacturingGuard(db,key,value,'guard-current-material-reservation',{id:String(id),now});},
guardCompleteRouting(key:string,value:"completed-routing",value2:string,id:string){return completedRoutingGuard(key,value,value2,id);},
 prepareOutputReport(value:number,value2:number,value3:number,value4:number,id:string){return ownerWrite('order.output-report',[value,value2,value3,value4,id],String(id));},
async lastReportActor(id:string){return latestReportActor(id);},
guardIndependentPass(key:string,value:"independent-qc",id:string,expectedVersion:number,userId:string){return nativeManufacturingGuard(db,key,value,'guard-independent-qc',{orderId:id,version:expectedVersion,userId});},
async currentReportActor(id:string,expectedVersion:number){return nativeManufacturingReadFirst<string>('report-actor-version',{orderId:id,version:expectedVersion},db);},
guardIndependentFail(key:string,value:"independent-qc",id:string,expectedVersion:number,userId:string){return nativeManufacturingGuard(db,key,value,'guard-independent-qc',{orderId:id,version:expectedVersion,userId});},
async lastOutputReportActor(id:string){return latestReportActor(id);},
async operation(operationId:string,specification_id:string | number | null){return specification_id==null
      ? null
      : nativeManufacturingReadFirst<Row>('specification-operation',{id:operationId,specificationId:String(specification_id)},db);},
guardOperationSequence(key:string,value:"routing-sequence",value2:string,value3:number,id:string){return completedRoutingGuard(key,value,value2,id,value3);},
 prepareOperationEvent(value:string,id:string,operationId:string,next:number,laborMinutes:number,machineMinutes:number,reason:string,userId:string,now:number){return ownerWrite('order.operation-event',[value,id,operationId,next,laborMinutes,machineMinutes,reason,userId,now],String(id));},
 prepareReservationRelease(id:string){return ownerWrite('order.reservation-release',[id],String(id));},
 prepareOrderTransition(status:string,now:number,id:string){return ownerWrite('order.transition',[status,now,id],String(id));},
 prepareOrderEvent(value:string,id:string,next:number,action:"cancel" | "reserve" | "issue" | "report" | "pass-qc" | "fail-qc" | "rework" | "complete-operation",userId:string,reason:string,status:string,value2:string,now:number){return ownerWrite('order.event',[value,id,next,action,userId,reason,status,value2,now],String(id));},
async detailedOrder(id:string,companyId:string,branchId:string | null,_branchId2:string | null){return nativeManufacturingReadFirst<Row>('order-detail',{id,companyId,branchId:branchId ?? undefined},db);},
async orderReservations(id:string){return nativeManufacturingReadAll<Row>('material-reservations',{orderId:id},db);},
async orderEvents(id:string){return nativeManufacturingReadAll<Row>('order-events',{orderId:id},db);},
async costSnapshot(id:string){return nativeManufacturingReadFirst<Row>('cost-snapshot',{orderId:id},db);},
async productGenealogy(id:string){return nativeManufacturingReadAll<Row>('product-genealogy',{orderId:id},db);},
async orderPostings(id:string){return nativeManufacturingReadAll<Row>('order-postings',{orderId:id},db);},
async orderOperations(id:string,specification_id:string | number | null){return specification_id==null
      ? emptyRows<Row>()
      : nativeManufacturingReadAll<Row>('order-operations',{orderId:id,specificationId:String(specification_id)},db);},
async lotGenealogy(id:string){return nativeManufacturingReadAll<Row>('lot-genealogy',{orderId:id},db);},
async openOrders(companyId:string,branchId:string | null,_branchId2:string | null){return nativeManufacturingReadAll<Row>('open-orders',{companyId,branchId:branchId ?? undefined},db);}};}
