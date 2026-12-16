import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {CountRow} from '@erpx/inventory-server/public/count-contract';
import {initialPhysicalStockCommerceSourceLocks} from '@erpx/commerce-server/adapters/initial-physical-stock-count-sources';
import {posInitialPhysicalStockAccountingLocks} from '@erpx/pos-server/public/initial-physical-stock-sources';
import {nativeCommerceReadFirst} from './native-commerce-read';
export {initialPhysicalStockMasterChoices,initialPhysicalStockMasterSource} from '@erpx/commerce-server/adapters/initial-physical-stock-count-sources';
export function posInitialPhysicalStockCommerceLocks(database:SqlDatabase){return [...initialPhysicalStockCommerceSourceLocks(database),...posInitialPhysicalStockAccountingLocks(database)];}
/** Fresh creation source; after creation the retained Inventory receipt lineage
 * stands independently of later legitimate POS settings changes. */
export async function posInitialPhysicalStockCommerceSource(database:SqlDatabase,companyId:string,warehouseId?:string){
 return nativeCommerceReadFirst<CountRow>('commerce_rd_pos_initial_stock_source',[warehouseId??null,warehouseId??null,companyId],database);
}
