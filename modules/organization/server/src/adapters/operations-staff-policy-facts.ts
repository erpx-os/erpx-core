import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeOrgOne } from './native-organization-owner-write';
export function StaffPolicyOrganizationFacts(database: SqlDatabase) {
    return { readRequestRouteHead(companyId: string, department_id: string) {
            return nativeOrgOne<{
                person_id: string;
                version: number;
            }>(database, companyId, 'staff_policy_request_route_head', [companyId, department_id]);
        } };
}
