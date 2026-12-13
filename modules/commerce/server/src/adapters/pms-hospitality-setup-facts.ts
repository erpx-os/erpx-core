import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { SqlValueRow } from "@erpx/platform-runtime-server/public/runtime/sql";
import { nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';
export function pmsHospitalitySetupCommerceFacts(db: SqlDatabase) {
    return {
        commerce: (facts: {
            company: string;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_hospitality_setup_commerce', [facts.company], db),
        warehouses: (facts: {
            company: string;
            branch: string;
        }) => nativeCommerceReadAll<{ id: string; name: string }>('commerce_rd_warehouse_branch_active', [facts.company, facts.branch], db),
        products: (facts: {
            company: string;
        }) => nativeCommerceReadAll<SqlValueRow>('commerce_rd_hospitality_setup_products', [facts.company], db),
        stock: (facts: {
            company: string;
            branch: string;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_hospitality_setup_stock', [facts.company, facts.branch], db)
    };
}
