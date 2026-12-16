import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeInventoryReadAll} from './native-inventory-read';
export function commerceEntrypointInventoryFacts(db:SqlDatabase){return {
 lotRecords:(companyId:string,branchId:string|null)=>nativeInventoryReadAll<Record<string,unknown>>('inventory_rd_commerce_lot_records',[companyId,branchId,branchId],db)
};}
