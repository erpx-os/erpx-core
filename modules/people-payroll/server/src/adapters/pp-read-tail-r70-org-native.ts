import 'server-only';
import { nativePpGuard } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import type { SqlDatabase, SqlResult } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativePeoplePayrollReadAll,
} from './native-people-payroll-read';

/** Organization/Identity Access producer ports (G4 read-tail r70). SQL lives
 * in the owner Rust registries; wrappers plan a kind and run it on the caller's
 * open unit. */

const PP_GUARD_ORG_AUTHORITY_HOLDER = 'pp_guard_org_authority_holder';
const PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT = 'pp_guard_org_active_level_engagement';
const PP_GUARD_ORG_PERSON_ACTIVE_LEVEL = 'pp_guard_org_person_active_level';

const all = <T>(kind: string, values: unknown[], db: SqlDatabase) => nativePeoplePayrollReadAll<T>(kind, values, db);
const rows = <T>(result: SqlResult<T>) => ({ results: result.results });

export function organizationDepartmentPowerKinds(db: SqlDatabase, companyId: string, scopeId: string, personId: string, now: number) {
  return all<{ kind: string }>('people_payroll_rd_org_department_power_kinds', [companyId, scopeId, personId, now], db)
    .then(result => rows(result).results.map(row => row.kind));
}
export function organizationChannelMemberIds(db: SqlDatabase, companyId: string, userId: string) {
  return all<{ id: string }>('people_payroll_rd_org_channel_member', [companyId, userId], db).then(result => result.results.map(row => row.id));
}
export function organizationPayrollPeopleRows(db: SqlDatabase, companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null, value: string | null, value2: string | null, value3: string | null, value4: string | null, value5: string | null) {
  return all<Record<string, unknown>>('people_payroll_rd_org_payroll_people_rows', [companyId, branchId, branchId2, departmentId, departmentId2, value, value2, value3, value4, value5], db).then(rows);
}
export function organizationDirectoryPerson(db: SqlDatabase, value: string | null, value2: string | null, personId: string, companyId: string, value3: string | null, value4: string | null, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) {
  return all<Record<string, string | number | null>>('people_payroll_rd_org_directory_person', [value, value2, personId, companyId, value3, value4, branchId, branchId2, departmentId, departmentId2], db).then(result => result.results[0] ?? null);
}
export function organizationPositionPackagesByPackage(db: SqlDatabase, companyId: string, packageId: string) {
  return all<{ id: string; title: string; version: number }>('people_payroll_rd_org_position_packages_by_package', [companyId, packageId], db).then(rows);
}
export function organizationPositionPackagesByPosition(db: SqlDatabase, companyId: string) {
  return all<Record<string, unknown>>('people_payroll_rd_org_position_packages_by_position', [companyId], db).then(rows);
}
export function organizationLevelPolicy(db: SqlDatabase, companyId: string, levelId: string) {
  return all<{ level_name: string; annual_days: number; sick_days: number }>('people_payroll_rd_org_level_policy', [companyId, levelId], db).then(result => result.results[0] ?? null);
}
export function organizationRosterEscalationDepartments(db: SqlDatabase) {
  return all<{ company_id: string; department_id: string; branch_id: string | null }>('people_payroll_rd_org_roster_escalation_departments', [], db).then(rows);
}
export function organizationLeaveDefaultCatalog(db: SqlDatabase, companyId: string) {
  return all<{ level_id: string; version: number; policy_version_id: string; name: string; effective_from: string; annual_days: number; sick_days: number }>('people_payroll_rd_org_leave_default_catalog', [companyId], db).then(rows);
}
export function identityPersonCompanyUser(db: SqlDatabase, id: string, companyId: string, userId: string) {
  return all<{ id: string }>('people_payroll_rd_iam_person_company_user', [id, companyId, userId], db).then(result => result.results[0]?.id ?? null);
}
export function verifiedProvisioningUsers(db: SqlDatabase, companyId: string, personId: string, account: string, connectionId: string) {
  return all<{ user_id: string }>('people_payroll_rd_tech_verified_users', [companyId, personId, companyId, personId, companyId, account, connectionId], db)
    .then(result => result.results.map(row => row.user_id));
}

export function organizationAuthorityHolderGuard(key: string, companyId: string, scopeId: string, kind: string, userId: string) {
  return nativePpGuard(PP_GUARD_ORG_AUTHORITY_HOLDER, key, 'authority-holder', [companyId, scopeId, kind, userId]);
}
export function organizationActiveLevelEngagementGuard(key: string, engagementId: string) {
  return nativePpGuard(PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT, key, 'active-level', [engagementId]);
}
export function organizationPersonActiveLevelGuard(key: string, personId: string) {
  return nativePpGuard(PP_GUARD_ORG_PERSON_ACTIVE_LEVEL, key, 'active-level', [personId]);
}
