import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {commerceQualityHoldOrigin,commerceQualitySourceReadLocks} from "@erpx/commerce-server/public/quality-purchase-sources";
import {nativeQualityLock,nativeQualityPlanFirst} from "./native-quality-read";
import {QUALITY_LOCK_PURCHASE_SOURCES} from "./native-quality-lock";
type QualitySource={id:string;company_id:string;branch_id:string;warehouse_id:string;product_id:string;lot_id:string|null;source_type:string|null;source_id:string|null;spec_id:string|null;spec_version:number|null;created_by:string;held_quantity_milli:number};
type QualityPurchaseSource={hold:QualitySource;kind:"advanced"|"receipt"|"customer-return";capabilities:readonly string[];stockCapability:"supply.stock"|"inventory.stock-core";financeCapability:"finance.inventory-valuation"|"finance.sales-posting";witness:string};
const image=(row:QualitySource)=>JSON.stringify({id:row.id,company:row.company_id,branch:row.branch_id,warehouse:row.warehouse_id,product:row.product_id,lot:row.lot_id,sourceType:row.source_type,sourceId:row.source_id,spec:row.spec_id,specVersion:row.spec_version,creator:row.created_by,quantity:row.held_quantity_milli});
/** A partial scrap's remaining hold inherits only through the posted original
 * Count, reciprocal hold/Count FKs and immutable disposition post evidence. */
export async function qualityHoldPurchaseSource(database:SqlDatabase,scope:{companyId:string;branchId:string|null},id:string):Promise<QualityPurchaseSource>{
 const hold=await nativeQualityPlanFirst<QualitySource>("quality_rd_hold_source",[id,scope.companyId,scope.branchId,scope.branchId],database);
 if(!hold)throw new ApiError(404,"QUALITY_HOLD_NOT_FOUND","Quality hold not found in the current workspace.");
 const root=await nativeQualityPlanFirst<QualitySource>("quality_rd_hold_source_root",[id,scope.companyId],database);
 if(!root)throw new ApiError(404,"QUALITY_HOLD_NOT_FOUND","The original Quality source is unavailable.");
 if(!root.spec_id){
  const origin=await commerceQualityHoldOrigin(database,{id:root.id,companyId:root.company_id,branchId:root.branch_id,warehouseId:root.warehouse_id,productId:root.product_id,lotId:root.lot_id,sourceType:root.source_type,sourceId:root.source_id,createdBy:root.created_by,quantityMilli:Number(root.held_quantity_milli)});
  if(origin)return {hold,kind:origin.kind,capabilities:origin.capabilities,stockCapability:origin.stockCapability,financeCapability:origin.financeCapability,witness:JSON.stringify([image(hold),image(root),origin.witness])};
 }
 return {hold,kind:"advanced",capabilities:["supply.quality"],stockCapability:"supply.stock",financeCapability:"finance.inventory-valuation",witness:JSON.stringify([image(hold),image(root),"advanced"])};
}
/** Named source relation leases, before the first business snapshot. */
export async function qualityPurchaseSourceReadLocks(database:SqlDatabase){return [...commerceQualitySourceReadLocks(database),...(await nativeQualityLock(QUALITY_LOCK_PURCHASE_SOURCES,database))];}
