import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
/** Read-only spare projection shared by the retained workspace selector. */
export interface InventorySparesRepository{availableStock(companyId:string,branchId:string):Promise<{warehouse_id:string;warehouse_name:string;product_id:string;sku:string;product_name:string;unit:string;tracking_mode:string;available_milli:number}[]>;
availableLots(companyId:string,branchId:string):Promise<{lot_id:string;warehouse_id:string;product_id:string;lot_code:string|null;serial_number:string|null;quantity_milli:number;version:number;expiry_date:string|null}[]>;}
export async function readAvailableServiceSpares(r:InventorySparesRepository,a:WorkContext,branchId:string){
 const stock=(await r.availableStock(a.companyId,branchId));
 const lots=(await r.availableLots(a.companyId,branchId));
 return {stock,lots};
}
