import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {CountRow} from '@erpx/inventory-server/public/count-contract';
import {nativeCommerceReadFirst} from './native-commerce-read';
export {initialPhysicalStockMasterChoices,initialPhysicalStockMasterSource,initialPhysicalStockCommerceSourceLocks as manufacturingInitialPhysicalStockCommerceLocks} from '@erpx/commerce-server/adapters/initial-physical-stock-count-sources';
/** Private source identity. The shared settings row alone never grants this source. */
export async function manufacturingInitialPhysicalStockCommerceSource(database:SqlDatabase,companyId:string){
 return nativeCommerceReadFirst<CountRow>('commerce_rd_mfg_initial_stock_source',[companyId],database);
}
