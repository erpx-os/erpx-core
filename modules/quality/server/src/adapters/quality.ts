import {nativeQualityPlanFirst,nativeQualityWriteStatement} from './native-quality-read';
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import 'server-only';
import {nativeQualityHoldDetail} from '../../../ui/src/public/server';
import type {NativeQualityWorkContextHold} from '../../../ui/src/public/server';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";

import type {SqlStatement} from '@erpx/platform-runtime-server/public/runtime/types';
import {createQualityApplication,type QualityRepository} from '@erpx/quality-server/application/quality';
import type {QualityRow as Row,ReceiptQualityHold} from '@erpx/quality-server/domain/quality';

/** Native owner read of the retained Quality detail facts. The
 * projection, source gate, eligibility and purchase history decision live in
 * the Rust owner port (`quality_read.rs`); this adapter only
 * binds the current request context. No TypeScript SQL or policy remains in the
 * retained `getQualityHold` read family. */
function holdRow(h:NativeQualityWorkContextHold):Row{return {
  id:h.id,company_id:h.companyId,branch_id:h.branchId,warehouse_id:h.warehouseId,
  product_id:h.productId,lot_id:h.lotId,reason:h.reason,due_date:h.dueDate,status:h.status,
  created_by:h.createdBy,last_inspector:h.lastInspector,last_result:h.lastResult,
  released_by:h.releasedBy,release_reason:h.releaseReason,released_at:h.releasedAt,
  version:h.version,created_at:h.createdAt,updated_at:h.updatedAt,spec_id:h.specId,
  spec_version:h.specVersion,quantity_scope:h.quantityScope,held_quantity_milli:h.heldQuantityMilli,
  source_type:h.sourceType,source_id:h.sourceId,cancel_requested_by:h.cancelRequestedBy,
  cancel_reason:h.cancelReason,cancelled_by:h.cancelledBy,cancelled_at:h.cancelledAt,
  disposition_kind:h.dispositionKind,disposition_reason:h.dispositionReason,
  disposition_requested_by:h.dispositionRequestedBy,disposition_count_id:h.dispositionCountId,
  disposition_quantity_milli:h.dispositionQuantityMilli,disposed_by:h.disposedBy,
  disposed_at:h.disposedAt,inspection_count:h.inspectionCount,product_name:h.productName,
  product_unit:h.productUnit,tracking_mode:h.trackingMode,warehouse_name:h.warehouseName,
  lot_code:h.lotCode,serial_number:h.serialNumber,expiry_date:h.expiryDate,eligible_count:h.eligibleCount,
};}

function application(actor:WorkContext,provided?:SqlDatabase){let resource:Promise<SqlDatabase>|null=provided?Promise.resolve(provided):null;return createQualityApplication({clock:{now:()=>Date.now()},repository:async()=>repository(await (resource??=holdingResources(actor.holdingId).then(r=>r.write)),actor)});}
function repository(write:SqlDatabase,actor:WorkContext):QualityRepository<SqlStatement[]>{return {
  receiptHold:async(input,now)=>{
    if(!input.id||!input.productId||!(input.quantityMilli>0))throw new BusinessRuleError(400,'CUSTOMER_RETURN_HOLD_INVALID','Review the customer-return Quality hold request.');
    const spec=await nativeQualityPlanFirst<{id:string;version:number}>('quality_rd_customer_return_active_spec',[actor.companyId,input.productId],write);
    const steps:SqlStatement[]=[];
    if(spec)steps.push(nativeQualityWriteStatement(write,'quality_rd_customer_return_hold_spec_guard',[input.key,'quality-spec',spec.id,Number(spec.version)]));
    steps.push(
      nativeQualityWriteStatement(write,'quality_rd_customer_return_hold_insert',[input.id,actor.companyId,input.branchId,input.warehouseId,input.productId,input.reason,input.dueDate,actor.userId,now,now,input.lotId??null,input.quantityMilli,'customer_return',input.sourceId,spec?.id??null,spec?Number(spec.version):null]),
      nativeQualityWriteStatement(write,'quality_rd_customer_return_hold_notification',[input.key,input.id]),
    );
    return steps;
  }
 };}
async function translated<Result>(action:()=>Promise<Result>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}

/** Native detail_core read. The owner enforces current scope, Company/branch
 * and purchase history; the client verifies the WorkContext snapshot. */
export async function getQualityHold(actor:WorkContext,id:string,_provided?:SqlDatabase){
  const detail=await nativeQualityHoldDetail(actor,id);
  return holdRow(detail.hold);
}
/** Original protective receiving/return effects compose under the full named
 * Commerce owner. Shared quarantine facts never acquire a management gate. */
export function receiptQualityHoldSteps(db:SqlDatabase,actor:WorkContext,input:ReceiptQualityHold){return translated(()=>application(actor,db).receiptQualityHoldSteps(input));}
