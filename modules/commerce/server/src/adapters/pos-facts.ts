import "server-only";
import {type SqlValueRow} from '@erpx/platform-runtime-server/public/runtime/sql';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeCommerceReadAll,nativeCommerceReadFirst} from './native-commerce-read';
export function PosReadCommerceFacts(db: SqlDatabase) {
    return {
        readCommerceProducts1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_pos_active_product_count',[facts.company,facts.branch,facts.branch2],db),
        readCommerceSettings1: (facts: {
            company: string;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_settings_by_company', [facts.company], db),
        readCommerceSettings2: (facts: {
            company: string;
        }) => nativeCommerceReadFirst<SqlValueRow>('commerce_rd_currency_by_company', [facts.company], db),
        readCommerceWarehouses1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativeCommerceReadAll<SqlValueRow>('commerce_rd_pos_warehouses_all',[facts.company,facts.branch,facts.branch2],db)
    };
}
