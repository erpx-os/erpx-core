import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {organizationActiveLevelEngagementGuard, organizationEngagementActiveLevelAbsent, organizationEngagementLevelActiveGuard, organizationPayrollPeopleRows} from '@erpx/people-payroll-server/public/organization-authority-people';
export function payrollOrganizationFacts(database: SqlDatabase) {
    return { readListPeopleRows(companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null, value: string | null, value2: string | null, value3: string | null, value4: string | null, value5: string | null) {
            return organizationPayrollPeopleRows(database, companyId, branchId, branchId2, departmentId, departmentId2, value, value2, value3, value4, value5);
        },
        readAssignPayGroupMissing(engagementId: string, companyId: string) { return organizationEngagementActiveLevelAbsent<Record<string, unknown>>(database, engagementId, companyId).then(result => result.results[0] ?? null); },
        guard36(key: string, value: "active-level", engagementId: string) { return organizationActiveLevelEngagementGuard(key, engagementId); },
        guard47(key: string, value: "active-level", engagementId: string) { return organizationEngagementLevelActiveGuard(key, engagementId); } };
}
