import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeInventoryReadFirst} from './native-inventory-read';
const schemaKinds={initial:'inventory_rd_schema_ready_initial',manufacturing:'inventory_rd_schema_ready_manufacturing',pos:'inventory_rd_schema_ready_pos'} as const;
const recordKinds={transfer:'inventory_rd_record_exists_transfer',transit:'inventory_rd_record_exists_transit',"landed-cost":'inventory_rd_record_exists_landed_cost'} as const;
/** Owner-native r49 readiness probe. The Rust plan owns the whitelisted
 * `to_regclass` text; the caller selects only the fixed source kind. */
export async function schemaReady(database:SqlDatabase,source:keyof typeof schemaKinds):Promise<boolean>{
  return (await nativeInventoryReadFirst<{ready:boolean}>(schemaKinds[source],[],database))?.ready===true;
}
/** Owner-native r49 record-existence probe used before a purchased read. */
export async function inventoryRecordExists(database:SqlDatabase,kind:keyof typeof recordKinds,id:string):Promise<boolean>{
  return !!(await nativeInventoryReadFirst<Record<string,unknown>>(recordKinds[kind],[id],database));
}

/** Owner-native successors of the r33 scoped-field point reads. The Rust
 * registry owns every byte-identical statement; these bridges emit no SQL and
 * execute on the caller's already-open unit. */

export async function transferStatus(database:SqlDatabase,id:string,companyId:string):Promise<{status:string}|null>{
  return nativeInventoryReadFirst<{status:string}>('inventory_rd_transfer_status',[id,companyId],database);
}

/** Count-attachment owner witness image. The caller compares the exact text. */
export async function countAttachmentImage(database:SqlDatabase,id:string,companyId:string):Promise<string|null>{
  const row=await nativeInventoryReadFirst<{image:string}>('inventory_rd_count_attachment_image',[id,companyId],database);
  return row?.image??null;
}

/** Count-attachment controlled-disposal witness image. */
export async function countAttachmentQualityImage(database:SqlDatabase,id:string,companyId:string):Promise<string|null>{
  const row=await nativeInventoryReadFirst<{image:string}>('inventory_rd_count_attachment_quality_image',[id,companyId],database);
  return row?.image??null;
}

/** Attachment-read Inventory lot image for the selected lot ids. */
export async function attachmentLotImage(database:SqlDatabase,companyId:string,lotIds:readonly string[]):Promise<string|null>{
  const row=await nativeInventoryReadFirst<{image:string}>('inventory_rd_attachment_lot_image',[companyId,JSON.stringify(lotIds)],database);
  return row?.image??null;
}

/** Attachment-read Quality disposal witness image. */
export async function attachmentQualityImage(database:SqlDatabase,id:string,companyId:string):Promise<string|null>{
  const row=await nativeInventoryReadFirst<{image:string}>('inventory_rd_attachment_quality_image',[id,companyId],database);
  return row?.image??null;
}

/** Stock-history existence probe with the original warehouse/product pairs and
 * the excluded count id in the same bind order. */
export async function stockHistoryExists(database:SqlDatabase,warehouseId:string,productId:string,except:string|null):Promise<boolean>{
  const row=await nativeInventoryReadFirst<{history:boolean}>('inventory_rd_stock_history_exists',[warehouseId,productId,warehouseId,productId,warehouseId,productId,warehouseId,productId,warehouseId,productId,warehouseId,productId,except,except],database);
  return row?.history===true;
}

/** Count-record existence probe used before the purchased read gate. */
export async function countRecordExists(database:SqlDatabase,id:string):Promise<boolean>{
  return !!(await nativeInventoryReadFirst<Record<string,unknown>>('inventory_rd_count_record_exists',[id],database));
}
