import {commerceInventoryTransitSourcesStockEffects} from '@erpx/inventory-server/public/commerce-stock-owner-effects';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeCommerceGuard,nativeCommerceReadFirst} from './native-commerce-read';
function ownerGuard(db:SqlDatabase,key:string,value:string,kind:string,args:(string|number|null)[]){return nativeCommerceGuard(db,key,value,kind,args);}
import type { TransferRow as Row } from '@erpx/inventory-server/public/transfer-contract';
export function inventoryTransitSources(db: SqlDatabase) {
    return { guardActiveLocation(key: string, value: string, value2: string | number | null, company_id: string | number | null, value3: string | number | null) { return ownerGuard(db,key,value,'commerce_rd_transit_active_location',[value2,company_id,value3]); },
        guardSourceStock(key: string, value: string, source_warehouse_id: string | number | null, product_id: string | number | null, source_version: string | number | null, source_quantity_milli: string | number | null, source_value_minor: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_stock_snapshot', [source_warehouse_id, product_id, source_version, source_quantity_milli, source_value_minor]); },
        guardProductVersion(key: string, value: string, product_id: string | number | null, companyId: string, product_version: string | number | null) { return ownerGuard(db,key,value,'commerce_rd_transit_product_version',[product_id,companyId,product_version]); },
        prepareDispatchStock(quantity_milli: string | number | null, value_minor: string | number | null, source_warehouse_id: string | number | null, product_id: string | number | null) {
            return commerceInventoryTransitSourcesStockEffects(db).prepareDispatchStock(quantity_milli, value_minor, source_warehouse_id, product_id);
        },
        async targetStock(target_warehouse_id: string | number | null, product_id: string | number | null) { return nativeCommerceReadFirst<Row>('commerce_rd_stock_by_warehouse_product',[target_warehouse_id,product_id],db); },
        guardTargetStockVersion(key: string, value: string, target_warehouse_id: string | number | null, product_id: string | number | null, version: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_stock_version', [target_warehouse_id, product_id, version]); },
        guardTargetStockAbsent(key: string, value: string, target_warehouse_id: string | number | null, product_id: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_stock_absent', [target_warehouse_id, product_id]); },
        prepareTargetStock(target_warehouse_id: string | number | null, product_id: string | number | null) {
            return commerceInventoryTransitSourcesStockEffects(db).prepareTargetStock(target_warehouse_id, product_id);
        },
        prepareReceiveStock(qty: number, value: number, target_warehouse_id: string | number | null, product_id: string | number | null) {
            return commerceInventoryTransitSourcesStockEffects(db).prepareReceiveStock(qty, value, target_warehouse_id, product_id);
        } };
}
