import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeCommerceGuard } from './native-commerce-read';
import { COMMERCE_LOCK_ORDER_SOURCE_SHARE, nativeCommerceLock } from './native-commerce-lock';
export function planningResourceSources(db: SqlDatabase) {
    return { lockSourceOrder(id: string) { return nativeCommerceLock(COMMERCE_LOCK_ORDER_SOURCE_SHARE,db,[id]); },
        guardSourceOrderVersion(key: string, value: string, id: string, companyId: string, version: number) { return nativeCommerceGuard(db, key, value, 'commerce_rd_guard_order_confirmed_version', [id, companyId, version]); } };
}
