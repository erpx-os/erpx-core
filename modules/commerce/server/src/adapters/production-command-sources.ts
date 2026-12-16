import {commerceProductionCommandSourcesStockEffects} from '@erpx/inventory-server/public/commerce-stock-owner-effects';
import { COMMERCE_LOCK_STOCK_WAREHOUSE_UPDATE, nativeCommerceLock } from "./native-commerce-lock";
import { nativeCommerceGuard, nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type {Row} from '@erpx/commerce-server/public/commerce';
export function productionCommandSources(db: SqlDatabase) {
    return { async availableStock(warehouseId: string, product_id: string | number | null) {
            return nativeCommerceReadFirst<{
                available: number;
                version: number;
            }>('commerce_rd_production_stock_available',[warehouseId, product_id],db);
        }, async products(companyId: string) {
            const results = await nativeCommerceReadAll<Row>('commerce_rd_production_products', [companyId], db);
            return { results };
        },
        async warehouses(companyId: string, branchId: string | null, branchId2: string | null) {
            const results = await nativeCommerceReadAll<Row>('commerce_rd_warehouses_active', [companyId, branchId, branchId2], db);
            return { results };
        },
        async demandSources(companyId: string, branchId: string | null, branchId2: string | null) {
            const results = await nativeCommerceReadAll<Row>('commerce_rd_production_demand_sources', [companyId, branchId, branchId2], db);
            return { results };
        },
        guardOutputProduct(key: string, value: "output", outputProductId: string, companyId: string) {
            return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_product_company_active', [outputProductId, companyId]);
        },
        guardMaterialProduct(key: string, value: string, productId: string, companyId: string) {
            return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_product_company_active', [productId, companyId]);
        },
        async activeWarehouse(warehouseId: string, companyId: string, branchId: string | null, branchId2: string | null) {
            return nativeCommerceReadFirst<Row>('commerce_rd_warehouse_active', [warehouseId, companyId, branchId, branchId2], db);
        },
        async demandSource(salesOrderId: string, companyId: string, warehouseId: string, value: number, output_product_id: string | number | null) {
            return nativeCommerceReadFirst<Row>('commerce_rd_production_demand_source', [salesOrderId, companyId, warehouseId, value, output_product_id], db);
        },
        async incomingSupply(companyId: string, warehouseId: string, dueDate: string, product_id: string | number | null) {
            const results = await nativeCommerceReadAll<Row>('commerce_rd_production_incoming_supply', [companyId, warehouseId, dueDate, product_id], db);
            return { results };
        },
        lockReserveStock(warehouse_id: string | number | null, product_id: string | number | null) { return nativeCommerceLock(COMMERCE_LOCK_STOCK_WAREHOUSE_UPDATE,db,[warehouse_id,product_id]); },
        guardReserveAvailability(key: string, value: string, warehouse_id: string | number | null, product_id: string | number | null, warehouse_id2: string | number | null, product_id2: string | number | null, required: number) {
            return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_stock_reserve_availability', [
                warehouse_id,
                product_id,
                warehouse_id2,
                product_id2,
                required,
            ]);
        },
        async materialStock(warehouse_id: string | number | null, product_id: string | number | null) {
            return nativeCommerceReadFirst<Row>('commerce_rd_stock_by_warehouse_product',[warehouse_id,product_id],db);
        },
        lockIssueStock(warehouse_id: string | number | null, product_id: string | number | null) { return nativeCommerceLock(COMMERCE_LOCK_STOCK_WAREHOUSE_UPDATE,db,[warehouse_id,product_id]); },
        guardIssueStock(key: string, value: string, warehouse_id: string | number | null, product_id: string | number | null, value2: number, amount: number, value3: number) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_stock_issue', [warehouse_id, product_id, value2, amount, value3]); },
        prepareStockIssue(amount: number, value: number, warehouse_id: string | number | null, product_id: string | number | null) {
            return commerceProductionCommandSourcesStockEffects(db).prepareStockIssue(amount, value, warehouse_id, product_id);
        },
        prepareOutputStock(warehouse_id: string | number | null, output_product_id: string | number | null, output: number, total: number) {
            return commerceProductionCommandSourcesStockEffects(db).prepareOutputStock(warehouse_id, output_product_id, output, total);
        } };
}
