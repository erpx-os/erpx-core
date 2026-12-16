import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeOrgStatement, nativeOrgAll, nativeOrgGuard, nativeOrgOne } from "./native-organization-owner-write";
export function StaffSettingsOrganizationFacts(database: SqlDatabase, companyId = '') {
    return { readListLevelsEffect(companyId: string) {
            return nativeOrgAll<{
                id: string;
                company_id: string;
                code: string;
                name: string;
                rank: number;
                level_number: number | null;
                active: number;
                version: number;
            }>(database, companyId, 'staff_settings_list_levels', [companyId]).then(results => ({ results }));
        },
        readSaveLevelPrevious(id: string, companyId: string) { return nativeOrgOne<{
            level_number: number | null;
        }>(database, companyId, 'staff_settings_read_level_number',[id,companyId]); },
        guard5(key: string, value: "level-version", id: string, companyId: string, expectedVersion: number) {
            return nativeOrgGuard('staff_settings_guard_level_version', key, value, [id, companyId, expectedVersion], database, companyId);
        },
        stageSaveLevelEffect(code: string, name: string, rank: number, value: 0 | 1, value2: number | null, now: number, id: string): Promise<SqlStatement> {
            return nativeOrgStatement(database, companyId, 'staff_level_update', [code, name, rank, value, value2, now, id], `staff-level:${id}:${now}`, now);
        },
        stageSaveLevelEffect2(recordId: string, ownerCompanyId: string, code: string, name: string, rank: number, value: 0 | 1, value2: number | null, now: number, now2: number): Promise<SqlStatement> {
            return nativeOrgStatement(database, ownerCompanyId, 'staff_level_insert', [recordId, ownerCompanyId, code, name, rank, value, value2, now, now2], `staff-level:${recordId}`, now);
        },
        guard8(key: string, value: "level-active", levelId: string, companyId: string) {
            return nativeOrgGuard('staff_settings_guard_level_active', key, value, [levelId, companyId], database, companyId);
        },
        readSetDepartmentHeadDepartment(id: string, companyId: string) {
            return nativeOrgOne<{
                branch_id: string | null;
            }>(database, companyId, 'staff_settings_read_department_branch',[id,companyId]);
        },
        guard14(key: string, value: "department", id: string, companyId: string) {
            return nativeOrgGuard('staff_settings_guard_department', key, value, [id, companyId], database, companyId);
        },
        guard15(key: string, value: "head-version", expectedVersion: number, id: string, id2: string, expectedVersion2: number) {
            return nativeOrgGuard('staff_settings_guard_head_version', key, value, [expectedVersion, id, id2, expectedVersion2], database, companyId);
        },
        stageSetDepartmentHeadEffect(id: string, ownerCompanyId: string, personId: string, value: number, userId: string, now: number): Promise<SqlStatement> {
            return nativeOrgStatement(database, ownerCompanyId, 'staff_department_head_upsert', [id, ownerCompanyId, personId, value, userId, now], `staff-department-head:${id}`, now);
        } };
}
