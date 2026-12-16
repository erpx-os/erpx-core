import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {CountRow} from '@erpx/inventory-server/public/count-contract';
import { nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';
import { COMMERCE_LOCK_SETUP_SHARE, COMMERCE_LOCK_STOCK_WRITER, nativeCommerceLockContract } from './native-commerce-lock';
/** Private current Commerce reference facts for the exact Inventory initial
 * physical count. No catalogue/Finance collection or caller SQL is accepted. */
export async function initialPhysicalStockCommerceSource(database:SqlDatabase,companyId:string){
 return nativeCommerceReadFirst<CountRow>('commerce_rd_initial_stock_source',[companyId],database);
}
export async function initialPhysicalStockMasterChoices(database:SqlDatabase,actor:Pick<WorkContext,'companyId'|'branchId'>){
 const [warehouses,products]=await Promise.all([
  nativeCommerceReadAll<CountRow>('commerce_rd_initial_count_warehouses',[actor.companyId,actor.branchId,actor.branchId],database),
  nativeCommerceReadAll<CountRow>('commerce_rd_count_active_stock_products',[actor.companyId],database),
 ]);return {warehouses,products};
}
export async function initialPhysicalStockMasterSource(database:SqlDatabase,actor:Pick<WorkContext,'companyId'|'branchId'>,warehouseId:string,productId:string){
 const [warehouse,product]=await Promise.all([
  nativeCommerceReadFirst<CountRow>('commerce_rd_warehouse_active',[warehouseId,actor.companyId,actor.branchId,actor.branchId],database),
  nativeCommerceReadFirst<CountRow>('commerce_rd_initial_count_stock_product',[productId,actor.companyId],database),
 ]);return warehouse&&product?{warehouse,product}:null;
}
export function initialPhysicalStockCommerceSourceLocks(database:SqlDatabase){return [...nativeCommerceLockContract(COMMERCE_LOCK_STOCK_WRITER,database),...nativeCommerceLockContract(COMMERCE_LOCK_SETUP_SHARE,database)];}
