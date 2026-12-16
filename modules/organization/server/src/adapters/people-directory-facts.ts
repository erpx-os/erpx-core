import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgAll, nativeOrgGuard, nativeOrgOne} from './native-organization-owner-write';
import {organizationDirectoryPerson, organizationPersonActiveLevelGuard} from '@erpx/people-payroll-server/public/organization-authority-people';
export function peopleDirectoryOrganizationFacts(database: SqlDatabase) {
    return { readDirectoryOptionsNodes(companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) {
            return nativeOrgAll(database, companyId, 'people_directory_nodes',[companyId,branchId,branchId2,departmentId,departmentId2]).then(results => ({ results }));
        },
        readDirectoryPersonPerson(value: string | null, value2: string | null, personId: string, companyId: string, value3: string | null, value4: string | null, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) {
            return organizationDirectoryPerson(database, value, value2, personId, companyId, value3, value4, branchId, branchId2, departmentId, departmentId2);
        },
        guard3(id: string, value: "branch", branchId: string, companyId: string) {
            return nativeOrgGuard('org_guard_branch_active', id, value, [branchId, companyId], database, companyId);
        },
        guard4(id: string, value: "department", departmentId: string | null, departmentId2: string | null, companyId: string, branchId: string) {
            return nativeOrgGuard('people_directory_guard_department', id, value, [departmentId, departmentId2, companyId, branchId], database, companyId);
        },
        readSaveDirectoryPersonPrevious(companyId: string, position_id: string | number) { return nativeOrgOne<{
            roster_required: number;
        }>(database, companyId, 'people_directory_roster_required',[companyId,position_id]); },
        readSaveDirectoryPersonNext(companyId: string, positionId: string) { return nativeOrgOne<{
            roster_required: number;
        }>(database, companyId, 'people_directory_roster_required',[companyId,positionId]); },
        guard27(commandId: string, value: "active-level", personId: string) {
            return organizationPersonActiveLevelGuard(commandId, personId);
        } };
}
