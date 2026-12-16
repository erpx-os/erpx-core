import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeCommerceGuard } from './native-commerce-read';
export function manufacturingAccountingSources(db: SqlDatabase) {
    return { guardInventoryMapping(key: string, value: "chart", companyId: string, chartId: string, inventoryAccountId: string) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_mfg_inventory_mapping', [companyId, chartId, inventoryAccountId]); },
        guardFunctionalCurrency(key: string, value: "production-currency", companyId: string, value2: string, value3: string) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_mfg_functional_currency', [companyId, value2, value3]); } };
}
