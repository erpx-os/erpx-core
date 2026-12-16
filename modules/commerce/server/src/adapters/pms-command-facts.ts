import {commercePmsCommandFactsStockEffects} from '@erpx/inventory-server/public/commerce-stock-owner-effects';
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';
import { COMMERCE_LOCK_STOCK_QUANTITY_UPDATE, nativeCommerceLock } from './native-commerce-lock';
export function pmsCommerceFacts(db: SqlDatabase) {
    return {
        readCommerceProducts: (facts: {
            companyId: string;
        }) => nativeCommerceReadAll<{
            id: string;
            name: string;
        }>('commerce_rd_pms_product_options',[facts.companyId],db),
        readCommerceWarehouses: (facts: {
            companyId: string;
            fact1: string;
        }) => nativeCommerceReadAll<{
            id: string;
            name: string;
        }>('commerce_rd_warehouse_branch_active', [facts.companyId, facts.fact1], db),
        readCommerceWarehouses2: (facts: {
            warehouseId: string;
            companyId: string;
            branchId: string;
        }) => nativeCommerceReadFirst<{id:string}>('commerce_rd_pms_warehouse_id',[facts.warehouseId,facts.companyId,facts.branchId],db),
        readCommerceStock: (facts: {
            warehouseId: string;
            productId: string;
        }) => nativeCommerceLock(COMMERCE_LOCK_STOCK_QUANTITY_UPDATE,db,[facts.warehouseId,facts.productId]).first<{
            quantity_milli: number;
            value_minor: number;
        }>(),
        updateCommerceStock: (facts: {
            q: number;
            cost: number;
            warehouseId: string;
            productId: string;
        }) => commercePmsCommandFactsStockEffects(db).updateCommerceStock(facts),
        readCommerceProducts2: (facts: {
            warehouseId: string;
            productId: string;
            companyId: string;
            branchId: string;
        }) => nativeCommerceReadFirst<{ '1': number }>('commerce_rd_pms_product_warehouse_scope',[facts.warehouseId,facts.productId,facts.companyId,facts.branchId],db)
    };
}
