import {commerceInventoryCountsSourcesStockEffects} from '@erpx/inventory-server/public/commerce-stock-owner-effects';
import { nativeCommerceGuard, nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { CountRow } from '@erpx/inventory-server/public/count-contract';
export function inventoryCountSources(db: SqlDatabase) {
    return { async activeWarehouses(companyId: string, branchId: string | null, branchId2: string | null) { return { results: await nativeCommerceReadAll<CountRow>('commerce_rd_warehouses_active', [companyId, branchId, branchId2], db) }; },
        async activeProducts(companyId: string) { return { results: await nativeCommerceReadAll<CountRow>('commerce_rd_count_active_products', [companyId], db) }; },
        async stockOptions(companyId: string, branchId: string | null, branchId2: string | null) { return {results:await nativeCommerceReadAll<CountRow>('commerce_rd_count_stock_options',[companyId, branchId, branchId2],db)}; },
        guardAbsentStock(key: string, value: string, warehouse: string | number | null, product_id: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_stock_absent', [warehouse, product_id]); },
        guardStockSnapshot(key: string, value: string, warehouse: string | number | null, product_id: string | number | null, snapshot_version: string | number | null, snapshot_quantity_milli: string | number | null, snapshot_value_minor: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_stock_snapshot', [warehouse, product_id, snapshot_version, snapshot_quantity_milli, snapshot_value_minor]); },
        async activeWarehouse(warehouseId: string, companyId: string, branchId: string | null, branchId2: string | null) { return nativeCommerceReadFirst<CountRow>('commerce_rd_warehouse_active', [warehouseId, companyId, branchId, branchId2], db); },
        async activeProduct(productId: string, companyId: string) { return nativeCommerceReadFirst<CountRow>('commerce_rd_product_active', [productId, companyId], db); },
        async currentStock(id: string | number | null, productId: string) { return nativeCommerceReadFirst<CountRow>('commerce_rd_stock_by_warehouse_product',[id,productId],db); },
        guardProductVersion(key: string, value: string, productId: string, version: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_product_active_version', [productId, version]); },
        guardWarehouseVersion(key: string, value: "warehouse", id: string | number | null, version: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_warehouse_version_active', [id, version]); },
        guardWarehouseActive(key: string, value: "warehouse", warehouse_id: string | number | null, companyId: string) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_warehouse_company_active', [warehouse_id, companyId]); },
        guardReviewProductVersion(key: string, value: string, product_id: string | number | null, product_version: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_product_active_version', [product_id, product_version]); },
        prepareStock(warehouse_id: string | number | null, product_id: string | number | null) {
            return commerceInventoryCountsSourcesStockEffects(db).prepareStock(warehouse_id, product_id);
        },
        prepareCountedStock(counted_quantity_milli: string | number | null, counted_value_minor: string | number | null, warehouse_id: string | number | null, product_id: string | number | null) {
            return commerceInventoryCountsSourcesStockEffects(db).prepareCountedStock(counted_quantity_milli, counted_value_minor, warehouse_id, product_id);
        } };
}
