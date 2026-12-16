import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeOrgAll } from './native-organization-owner-write';
export function RequestPageOrganizationFacts(database: SqlDatabase) {
    return { readRequestPageOptionsNodesResultcompanySettings(companyId: string, branchId: string | null, branchId2: string | null, branchId3: string | null, departmentId: string | null, departmentId2: string | null) {
            return nativeOrgAll<{
                id: string;
                kind: string;
                display_name: string;
                branch_id: string | null;
            }>(database, companyId, 'records_request_page_nodes', [companyId, branchId, branchId2, branchId3, departmentId, departmentId2]).then(results => ({ results }));
        } };
}
