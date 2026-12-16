import 'server-only';
import { nativePpGuard } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativePeoplePayrollReadAll,
} from './native-people-payroll-read';

/** Organization and Identity Access producer ports (G4 read-tail r71). SQL
 * lives in the PP owner registries; wrappers plan a kind and run it on the
 * caller's open unit. */

const PP_GUARD_ORG_FLOW_PUBLISHER = 'pp_guard_org_flow_publisher';
const PP_GUARD_ORG_ENGAGEMENT_LEVEL_ACTIVE = 'pp_guard_org_engagement_level_active';

const all = <T>(kind: string, values: unknown[], db: SqlDatabase) => nativePeoplePayrollReadAll<T>(kind, values, db);
const rows = <T>(result: { results: T[] }) => ({ results: result.results });
const first = <T>(result: { results: T[] }) => result.results[0] ?? null;

export function organizationAuthoritySeatOverview<T = Record<string, unknown>>(db: SqlDatabase, companyId: string) {
  return all<T>('people_payroll_rd_org_authority_seat_overview', [companyId], db).then(rows);
}
export function organizationFlowPublisherGuard(key: string, companyId: string, kind: string, scopeId: string, userId: string) {
  return nativePpGuard(PP_GUARD_ORG_FLOW_PUBLISHER, key, 'flow-publisher', [companyId, kind, scopeId, userId]);
}
export function organizationEngagementActiveLevelAbsent<T>(db: SqlDatabase, engagementId: string, companyId: string) {
  return all<T>('people_payroll_rd_org_engagement_active_level_absent', [engagementId, companyId], db).then(rows);
}
export function organizationEngagementLevelActiveGuard(key: string, engagementId: string) {
  return nativePpGuard(PP_GUARD_ORG_ENGAGEMENT_LEVEL_ACTIVE, key, 'engagement-level-active', [engagementId]);
}
export function organizationPositionPackageByPosition<T>(db: SqlDatabase, companyId: string, positionId: string) {
  return all<T>('people_payroll_rd_org_position_package_by_position', [companyId, positionId], db).then(first);
}
export function identityServicePeopleScope<T>(db: SqlDatabase, companyId: string, allScope: boolean, scopeNodeId: string) {
  return all<T>('people_payroll_rd_iam_service_people_scope', [companyId, allScope, scopeNodeId, scopeNodeId], db).then(rows);
}
export function identityLifecycleCases<T>(db: SqlDatabase, companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null, hrView: boolean) {
  return all<T>(hrView ? 'people_payroll_rd_iam_lifecycle_cases_hr' : 'people_payroll_rd_iam_lifecycle_cases_restricted',
    [companyId, branchId, branchId2, departmentId, departmentId2], db).then(rows);
}
export function identityLifecyclePreparation<T>(db: SqlDatabase, now: number, companyId: string) {
  return all<T>('people_payroll_rd_iam_lifecycle_preparation', [now, companyId], db).then(rows);
}
export function identityLifecycleClearanceOwners<T>(db: SqlDatabase, companyId: string, now: number) {
  return all<T>('people_payroll_rd_iam_lifecycle_clearance_owners', [companyId, now], db).then(rows);
}
export function identityLifecycleLinkedAccounts<T>(db: SqlDatabase, companyId: string, personId: string, companyId2: string, personId2: string, companyId3: string, activeOnly: boolean, account: string | null, account2: string | null, connectionId: string | null) {
  return all<T>('people_payroll_rd_iam_lifecycle_linked_accounts',
    [companyId, personId, companyId2, personId2, companyId3, activeOnly, account, account2, connectionId], db).then(rows);
}
