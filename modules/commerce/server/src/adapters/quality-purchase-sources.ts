import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {COMMERCE_LOCK_QUALITY_SOURCES,nativeCommerceLockContract} from "./native-commerce-lock";
import {nativeCommerceReadFirst} from "./native-commerce-read";
import {nativeCommerceReadPlan} from "./native-commerce-read";
type QualityHoldOrigin={id:string;companyId:string;branchId:string;warehouseId:string;productId:string;lotId:string|null;sourceType:string|null;sourceId:string|null;createdBy:string;quantityMilli:number};
type CommerceQualityOrigin={kind:"receipt"|"customer-return";ownerId:string;sourceId:string;capabilities:readonly string[];stockCapability:"supply.stock"|"inventory.stock-core";financeCapability:"finance.inventory-valuation"|"finance.sales-posting";witness:string};
/** Closed actual owner rows, reusable by Quality's correlated history scopes.
 * The expected hold identity comes from its actual approval receipt/ordinal;
 * source labels never create this relationship. The origin-rows text is
 * planned from the native fragment kind (`commerce_rd_quality_origin_rows`
 * in `native_commerce_read_sql.rs`); no SQL text lives here. */
let cache: Promise<string> | undefined;
export function commerceQualityOriginRowsAsync(): Promise<string> {
 if (!cache) {
  cache = nativeCommerceReadPlan('commerce_rd_quality_origin_rows', []).then(plan => plan.sql);
  cache.catch(() => { cache = undefined; });
 }
 return cache;
}
export async function commerceQualityHoldOrigin(database:SqlDatabase,hold:QualityHoldOrigin):Promise<CommerceQualityOrigin|null>{
 const kind=hold.sourceType==='goods_receipt'?'receipt':hold.sourceType==='customer_return'?'customer-return':null;if(!kind)return null;
 const row=await nativeCommerceReadFirst<{kind:'receipt'|'customer-return';owner_id:string;source_id:string;quantity_milli:number;value_minor:number}>('commerce_rd_quality_origin_row',[kind,hold.id,hold.companyId,hold.branchId,hold.warehouseId,hold.productId,hold.lotId,hold.quantityMilli,hold.sourceId,hold.createdBy],database);
 if(!row)return null;
 return {kind:row.kind,ownerId:row.owner_id,sourceId:row.source_id,capabilities:row.kind==='receipt'?["supply.receiving","supply.stock"]:["sales.orders","inventory.stock-core"],stockCapability:row.kind==='receipt'?"supply.stock":"inventory.stock-core",financeCapability:row.kind==='receipt'?"finance.inventory-valuation":"finance.sales-posting",witness:JSON.stringify(row)};
}
/** Full owner callers acquire these before their first source snapshot. */
export function commerceQualitySourceReadLocks(database:SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_QUALITY_SOURCES,database);}
