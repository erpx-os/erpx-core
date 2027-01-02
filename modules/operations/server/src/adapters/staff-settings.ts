import { operationsLevelHistoryEffects } from "@erpx/organization-server/public/operations-level-history-effects";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { companyAuthority, staffPeople, type StaffActor } from "@erpx/operations-server/public/staff-policy";
import { ApiError as NativeApiError } from '@erpx/platform-runtime-server/public/http';
import { createStaffSettingsApplication, type StaffSettingsRepository } from '@erpx/operations-server/application/staff-settings';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { StaffSettingsOrganizationFacts } from '@erpx/organization-server/public/operations-staff-settings-facts';
import { StaffSettingsPeoplePayrollFacts } from '@erpx/people-payroll-server/public/operations-staff-settings-facts';
/**
 * Reads-only surface. Every staff-settings write is now a native Operations
 * command; this module only lists levels/settings and stages the same
 * level-change statements used by People directory. It intentionally has no
 * command-ledger dependency, so no TypeScript writer can execute from here.
 */
export { levelSchema } from '@erpx/operations-server/domain/staff-settings';
export { levelAssignmentSchema } from '@erpx/operations-server/domain/staff-settings';
export { headSchema } from '@erpx/operations-server/domain/staff-settings';
function application(database: SqlDatabase) {
    const repository: StaffSettingsRepository<SqlStatement> = {
        readListLevelsEffect(...args) { return StaffSettingsOrganizationFacts(database).readListLevelsEffect(...args); },
        readStaffSettingsLevelspeopledepartmentscanManage(...args) { return StaffSettingsPeoplePayrollFacts(database).readStaffSettingsLevelspeopledepartmentscanManage(...args); },
        guard8(...args) { return StaffSettingsOrganizationFacts(database).guard8(...args); },
        stageLevelChangeStatementsEffect(value: string, engagementId: string, previous: string | null, levelId: string, userId: string, reason: string, key: string, now: number, companyId: string) {
            return operationsLevelHistoryEffects(database, companyId).stageChange(value, engagementId, previous, levelId, userId, reason, key, now);
        },
    };
    return createStaffSettingsApplication({
        repository,
        clock: { now: Date.now },
        companyAuthority: (...args) => fromNative(() => companyAuthority(database, ...args)),
        staffPeople: (...args) => fromNative(() => staffPeople(database, ...args)),
    });
}
async function fromNative<Result>(run: () => Promise<Result> | Result): Promise<Result> {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof NativeApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function invoke<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new NativeApiError(error.status, error.code, error.message);
        throw error;
    }
}
function invokeSync<Result>(run: () => Result) {
    try {
        return run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new NativeApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function staffSettings(db: SqlDatabase, actor: StaffActor) { return invoke(() => application(db).staffSettings(actor)); }
export function levelChangeStatements(db: SqlDatabase, key: string, actor: StaffActor, engagementId: string, levelId: string, previous: string | null, reason: string) { return invokeSync(() => application(db).levelChangeStatements(key, actor, engagementId, levelId, previous, reason)); }
