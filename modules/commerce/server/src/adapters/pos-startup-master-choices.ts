import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {posStartupMappingState} from '@erpx/commerce-server/adapters/pos-posting-setup-sources';
import {nativeCommerceReadAll} from './native-commerce-read';
import {COMMERCE_LOCK_SETUP_SHARE,nativeCommerceLockContract} from './native-commerce-lock';
export function posStartupMasterChoiceLocks(database:SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_SETUP_SHARE,database);}
export async function posStartupMasterChoices(database:SqlDatabase,actor:WorkContext){
 const [warehouses,products,mapping]=await Promise.all([
 nativeCommerceReadAll<{id:string;branch_id:string;code:string;name:string;status:string;version:number}>('commerce_rd_pos_startup_warehouses',[actor.companyId,actor.branchId,actor.branchId],database),
 nativeCommerceReadAll<{id:string;sku:string;name:string;item_type:string;tracking_mode:string;unit:string;price_minor:number;tax_bps:number;status:string;version:number}>('commerce_rd_pos_startup_products',[actor.companyId],database),
 posStartupMappingState(database,actor.companyId),
 ]);return {warehouses,products,mapping};
}
