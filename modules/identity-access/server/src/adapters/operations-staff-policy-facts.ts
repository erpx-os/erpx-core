import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeAll, executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityControlRead, planIdentityGuard, planIdentityStatement} from './native-control-read-plan';
import { type StaffPerson } from '@erpx/operations-server/public/staff-policy-contract';
export function StaffPolicyIdentityAccessFacts(database: SqlDatabase) {
    return { async readReadActiveStaffResults(companyId: string, now: number, now2: number, userId: string) {
            return executeNativeAll<StaffPerson>(database, await planIdentityControlRead('pc_staff_active_person', [companyId, now, now2, userId]));
        },
        guard4(key: string, step: string, userId: string, companyId: string, userId2: string, companyId2: string, now: number, now2: number) {
            return planIdentityGuard(database, companyId, key, step, 'pc_staff_person_assignment_guard', [userId, companyId, userId2, companyId2, now, now2]);
        },
        async readCompanyAuthorityEffect(assignmentId: string, companyId: string, value: string, now: number, now2: number) {
            return executeNativeFirst(database, await planIdentityControlRead('pc_staff_company_authority', [assignmentId, companyId, value, now, now2]));
        },
        guard6(key: string, value: "company-authority", assignmentId: string, companyId: string, value2: string, now: number, now2: number) {
            return planIdentityGuard(database, companyId, key, value, 'pc_staff_company_authority_guard', [assignmentId, companyId, value2, now, now2]);
        },
        readEligibleRoleUsersResults(company_id: string, role: "hr_admin" | "holding_owner", now: number, now2: number, role2: "hr_admin" | "holding_owner", branch_id: string | null, department_id: string | null) {
            return planIdentityStatement(database, 'pc_eligible_role_users', [company_id, role, now, now2, role2, branch_id, department_id])
                .all<{
                user_id: string;
            }>();
        },
        readRequestRouteEffect: async (user_id: string, companyId: string, now: number, now2: number, now3: number, branch_id: string | null, department_id: string | null) => await executeNativeFirst(database, await planIdentityControlRead('pc_staff_request_route', [user_id, companyId, now, now2, now3, branch_id, department_id]))
    };
}
