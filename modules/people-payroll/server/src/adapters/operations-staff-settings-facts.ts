import {peoplePayrollFinalOwnerProjections as organizationFinalOwnerProjections} from "@erpx/organization-server/public/people-payroll-final-owner-projections";
import { nativePeopleBatchC } from '@erpx/collaboration-server/public/native/native-people-batch-c';
const organizationFinalSources=organizationFinalOwnerProjections();
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePeoplePayrollReadAll} from "./native-people-payroll-read";
import {nativePpGuard} from "@erpx/people-payroll-server/adapters/native-people-payroll-command";
import {PP_GUARD_EVAL_ENGAGEMENT_COMPANY_VERSION} from "./pp-read-tail-r69-native";
export function StaffSettingsPeoplePayrollFacts(database: SqlDatabase) {
    return { readStaffSettingsLevelspeopledepartmentscanManage(companyId: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                display_name: string;
                branch_id: string | null;
                person_id: string | null;
                version: number | null;
                head_name: string;
            }>('people_payroll_rd_staff_settings_levels',[companyId],database);
        },
        readSaveLevelEffect(id: string, id2: string) { return nativePeoplePayrollReadAll('people_payroll_rd_staff_settings_save_effect',[id,id2],database).then(result=>result.results.length?result.results[0]:null); },
        readAssignLevelEngagement(id: string, companyId: string) {
            return nativePeoplePayrollReadAll<{
                person_id: string;
                position_id: string | null;
                manager_person_id: string | null;
                status: string;
                level_id: string | null;
                start_date: string;
                currency: string;
                branch_id: string | null;
                department_id: string | null;
            }>('people_payroll_rd_staff_settings_engagement',[id,companyId],database).then(result=>result.results.length?result.results[0]:null);
        },
        guard11(key: string, value: "engagement-version", id: string, companyId: string, expectedVersion: number) {
            return nativePpGuard(PP_GUARD_EVAL_ENGAGEMENT_COMPANY_VERSION, key, value, [id, companyId, expectedVersion]);
        },
        stageAssignLevelEffect(levelId: string, now: number, id: string, companyId: string) {
            return nativePeopleBatchC(database).assignLevel({ companyId, levelId, now, id });
        } };
}
