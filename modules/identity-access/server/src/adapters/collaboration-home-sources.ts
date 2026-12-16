import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {planIdentityGuard} from './native-control-read-plan';
export function collaborationHomeSources(db: SqlDatabase) {
    return { guardPersonAudience(key: string, value: string, userId: string, companyId: string, now: number, now2: number, departmentId: string | null, departmentId2: string | null, branchId: string | null, branchId2: string | null, branchId3: string | null) {
            return planIdentityGuard(db, companyId, key, value, 'pc_collaboration_home_person_guard', [userId, companyId, now, now2, departmentId, departmentId2, branchId, branchId2, branchId3]);
        } };
}
