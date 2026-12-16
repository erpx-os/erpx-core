import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativePmsGuard } from './native-pms-read';
export function collaborationHomeSources(_db: SqlDatabase) {
    void _db;
    return { guardPmsSource(key: string, value: string, user: string, id: string, companyId: string, value2: number | null, value3: number | null) {
            return nativePmsGuard('pms_guard_collaboration_source', key, value, [user, id, companyId, value2, value3]);
        } };
}
