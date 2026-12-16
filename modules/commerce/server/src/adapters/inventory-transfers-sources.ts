import {commerceInventoryTransfersSourcesStockEffects} from '@erpx/inventory-server/public/commerce-stock-owner-effects';
import { nativeCommerceGuard, nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { TransferRow } from '@erpx/inventory-server/public/transfer-contract';
export function inventoryTransferSources(db: SqlDatabase) {
    return { async availableStock(companyId: string, branchId: string | null, branchId2: string | null) { return {results:await nativeCommerceReadAll<TransferRow>('commerce_rd_transfer_stock_available',[companyId, branchId, branchId2],db)}; },
        async sourceStock(id: string | number | null, productId: string, companyId: string) { return nativeCommerceReadFirst<TransferRow>('commerce_rd_transfer_stock_source',[id, productId, companyId],db); }, async activeWarehouses(companyId: string) { const results = await nativeCommerceReadAll<TransferRow>('commerce_rd_transfer_active_warehouses', [companyId], db); return { results }; },
        guardSourceStock(key: string, value: string, warehouse: string | number | null, product_id: string | number | null, source_quantity_milli: string | number | null, source_value_minor: string | number | null, source_version: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_transfer_stock_snapshot', [warehouse, product_id, source_quantity_milli, source_value_minor, source_version]); },
        guardWarehouseVersion(key: string, value: string, value2: string | number | null, company_id: string | number | null, value3: string | number | null, value4: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_warehouse_branch_version_active', [value2, company_id, value3, value4]); },
        guardProductVersion(key: string, value: string, productId: string, product_version: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_product_active_version', [productId, product_version]); },
        guardReviewProductVersion(key: string, value: string, product_id: string | number | null, product_version: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_product_active_version', [product_id, product_version]); },
        async targetStock(target_warehouse_id: string | number | null, product_id: string | number | null) { return nativeCommerceReadFirst<TransferRow>('commerce_rd_stock_by_warehouse_product',[target_warehouse_id,product_id],db); },
        guardTargetStockVersion(key: string, value: string, target_warehouse_id: string | number | null, product_id: string | number | null, version: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_stock_version', [target_warehouse_id, product_id, version]); },
        guardTargetAbsent(key: string, value: string, target_warehouse_id: string | number | null, product_id: string | number | null) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_stock_absent', [target_warehouse_id, product_id]); },
        prepareTargetStock(target_warehouse_id: string | number | null, product_id: string | number | null) {
            return commerceInventoryTransfersSourcesStockEffects(db).prepareTargetStock(target_warehouse_id, product_id);
        },
        prepareSourceStockTransfer(quantity_milli: string | number | null, value_minor: string | number | null, source_warehouse_id: string | number | null, product_id: string | number | null) {
            return commerceInventoryTransfersSourcesStockEffects(db).prepareSourceStockTransfer(quantity_milli, value_minor, source_warehouse_id, product_id);
        },
        prepareTargetStockTransfer(targetQty: number, targetValue: number, target_warehouse_id: string | number | null, product_id: string | number | null) {
            return commerceInventoryTransfersSourcesStockEffects(db).prepareTargetStockTransfer(targetQty, targetValue, target_warehouse_id, product_id);
        } };
}
