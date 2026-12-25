import {commercePosCoreFactsStockEffects} from '@erpx/inventory-server/public/commerce-stock-owner-effects';
import "server-only";
import { type SqlValueRow } from '@erpx/platform-runtime-server/public/runtime/sql';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeCommerceReadFirst} from './native-commerce-read';
import {COMMERCE_LOCK_SETTINGS_ROW_UPDATE,COMMERCE_LOCK_STOCK_PRODUCT_UPDATE,COMMERCE_LOCK_STOCK_ROW_UPDATE,COMMERCE_LOCK_WAREHOUSES_ACTIVE_SHARE,COMMERCE_LOCK_WAREHOUSE_ACTIVE_SHARE,nativeCommerceLock} from './native-commerce-lock';

/** r19: the product point read below delegates to the mounted native Commerce
 * command-plan port; its tabbed literal is the normalized authority text. */

export function posCoreCommerceFacts(db: SqlDatabase) {
    return {
        readCommerceStock1: (facts: {
            warehouse_id: string | number | boolean | null;
            productId: string;
        }) => nativeCommerceLock(COMMERCE_LOCK_STOCK_ROW_UPDATE,db,[facts.warehouse_id,facts.productId]).first<SqlValueRow>(),
        readCommerceStock2: (facts: {
            warehouse_id: string | number | boolean | null;
            productId: string;
        }) => nativeCommerceLock(COMMERCE_LOCK_STOCK_ROW_UPDATE,db,[facts.warehouse_id,facts.productId]).first<SqlValueRow>(),
        writeCommerceStock1: (facts: {
            quantityMilli: number;
            value: number;
            warehouse_id: string | number | boolean | null;
            productId: string;
        }) => commercePosCoreFactsStockEffects(db).writeCommerceStock1(facts),
        readCommerceSettings1: (facts: {
            company: string;
        }) => nativeCommerceLock(COMMERCE_LOCK_SETTINGS_ROW_UPDATE,db,[facts.company]).first<SqlValueRow>(),
        readCommerceWarehouses1: (facts: {
            warehouseId: string;
            company: string;
            branchId: string;
        }) => nativeCommerceLock(COMMERCE_LOCK_WAREHOUSE_ACTIVE_SHARE,db,[facts.warehouseId,facts.company,facts.branchId]).first<SqlValueRow>(),
        readCommerceWarehouses2: (facts: {
            company: string;
        }) => nativeCommerceLock(COMMERCE_LOCK_WAREHOUSES_ACTIVE_SHARE,db,[facts.company]).all<SqlValueRow>().then(result=>result.results),
        readCommerceSettings2: (facts: {
            company: string;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_currency_by_company', [facts.company], db),
        readCommerceWarehouses3: (facts: {
            warehouseId: string;
            company: string;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_pos_warehouse_by_id_active', [facts.warehouseId, facts.company], db),
        readCommerceProducts1: (facts: {
            productId: string;
            company: string;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_product_point', [facts.productId, facts.company], db),
        readCommerceProducts2: (facts: {
            productId: string;
            company: string;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_product_point', [facts.productId, facts.company], db),
        readCommerceStock3: (facts: {
            warehouse_id: string | number | boolean | null;
            product_id: string | number | boolean | null;
        }) => nativeCommerceLock(COMMERCE_LOCK_STOCK_ROW_UPDATE,db,[facts.warehouse_id,facts.product_id]).first<SqlValueRow>(),
        writeCommerceStock2: (facts: {
            quantity_milli: string | number | boolean | null;
            cost: number;
            warehouse_id: string | number | boolean | null;
            product_id: string | number | boolean | null;
        }) => commercePosCoreFactsStockEffects(db).writeCommerceStock2(facts),
        readCommerceProducts3: (facts: {
            register_id: string | number | boolean | null;
            productId: string;
            company: string;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_pos_core_catalog_product', [facts.register_id, facts.productId, facts.company], db),
        writeCommerceStock3: (facts: {
            warehouse_id: string | number | boolean | null;
            product_id: string | number | boolean | null;
        }) => nativeCommerceLock(COMMERCE_LOCK_STOCK_PRODUCT_UPDATE,db,[facts.warehouse_id,facts.product_id]).run(),
        writeCommerceStock4: (facts: {
            quantityMilli: number;
            restoredCost: number;
            warehouse_id: string | number | boolean | null;
            product_id: string | number | boolean | null;
        }) => commercePosCoreFactsStockEffects(db).writeCommerceStock4(facts)
    };
}
