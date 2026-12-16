import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgAll,nativeOrgGuard} from './native-organization-owner-write';
export function collaborationHomeSources(db: SqlDatabase) {
    return { branches(companyId: string, branchId: string | null, branchId2: string | null) {
            return nativeOrgAll<{
                id: string;
                display_name: string;
            }>(db, companyId, 'org_read_active_branches', [companyId, branchId, branchId2]).then(results => ({ results }));
        }, guardOrganizationAudience(key: string, value: "audience", id: string, companyId: string, kind: "branch" | "department") {
            return nativeOrgGuard('org_guard_node_active_scope', key, value, [id, companyId, kind], db, companyId);
        } };
}
