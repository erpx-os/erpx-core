import { finalRootOwnerProjectionSources as organizationProjectionSources } from "@erpx/organization-server/public/final-root-owner-projection-sources";
import { finalRootOwnerProjectionSources as people_payrollProjectionSources } from "@erpx/people-payroll-server/public/final-root-owner-projection-sources";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources as nativeHoldingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { policyRead as nativePolicyRead, policyNow as nativePolicyNow } from '@erpx/identity-access-server/public/iam-read-snapshot';

import { ApiError as NativeApiError } from '@erpx/platform-runtime-server/public/http';
import { type StaffActor, type RecordScope, type StaffPerson, type ApprovalRoute, reportingChain as purereportingChain } from '@erpx/operations-server/domain/staff-policy';
import { createStaffPolicyApplication, type StaffPolicyRepository } from '@erpx/operations-server/application/staff-policy';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { StaffPolicyIdentityAccessFacts } from '@erpx/identity-access-server/public/operations-staff-policy-facts';
import { StaffPolicyOrganizationFacts } from '@erpx/organization-server/public/operations-staff-policy-facts';
import { nativeSystemNotificationStatement } from '@erpx/collaboration-server/public/native/native-system-notification';
import {operationsOwnerVersionExists} from './identity-policy-version-guard';
import {operationsJoinSourceExists} from './join-source-exists';
import {nativeOperationsReadAll} from './native-operations-read';
export type { StaffActor } from '@erpx/operations-server/domain/staff-policy';
export type { RecordScope } from '@erpx/operations-server/domain/staff-policy';
export type { StaffPerson } from '@erpx/operations-server/domain/staff-policy';
export type { RouteStep } from '@erpx/operations-server/domain/staff-policy';
export type { ApprovalRoute } from '@erpx/operations-server/domain/staff-policy';
/** Route-snapshot checks staged downstream through the workflow public
 *  routeCheckAssertion helper, whose Rust planner admits only its closed
 *  ROUTE_CHECK_CONDITIONS byte-for-byte and fails closed on any other
 *  selector. Both conditions emitted here are closed entries (the
 *  department-head join first, then each engagement by Company), in the
 *  producer order and bind order below. The {query,args} shape stays at
 *  this producer because ApprovalRoute checks carry no command id or step;
 *  workflow staging supplies those when it converts each check to the
 *  wf_native_route_check_assertion descriptor. */
export function staffRouteChecks(people: StaffPerson[], companyId: string, head?: { departmentId: string; version: number }): NonNullable<ApprovalRoute["checks"]> {
    return [...(head ? [{ query: `${operationsJoinSourceExists(organizationProjectionSources.department_heads,'h',organizationProjectionSources.organization_nodes,'n','n.id=h.department_id',`h.department_id=? AND h.company_id=? AND h.version=? AND n.status='active'`)}`, args: [head.departmentId, companyId, head.version] }] : []), ...people.map(person => ({ query: operationsOwnerVersionExists(`(${people_payrollProjectionSources.hr_engagements}) hr_engagements`,` AND status='active'`), args: [person.engagement_id, companyId, person.engagement_version] }))];
}
function application(provided?: SqlDatabase) {
    let database = provided!;
    const repository: StaffPolicyRepository<SqlStatement> = { readStaffPeopleResults(companyId: string, now: number, now2: number, value: string | null, value2: string | null, value3: string | null, value4: string | null, value5: string | null) {
            return nativeOperationsReadAll<StaffPerson>('operations_rd_staff_people', [companyId, now, now2, value, value2, value3, value4, value5], database);
        },
        readRosterStaffPeopleResults(companyId: string, lastDate: string, firstDate: string, now: number, now2: number, departmentId: string) {
            return nativeOperationsReadAll<StaffPerson>('operations_rd_roster_staff_people', [companyId, lastDate, firstDate, now, now2, departmentId], database);
        },
        readReadActiveStaffResults(...args) { return StaffPolicyIdentityAccessFacts(database).readReadActiveStaffResults(...args); },
        guard4(...args) { return StaffPolicyIdentityAccessFacts(database).guard4(...args); },
        readCompanyAuthorityEffect(...args) { return StaffPolicyIdentityAccessFacts(database).readCompanyAuthorityEffect(...args); },
        guard6(...args) { return StaffPolicyIdentityAccessFacts(database).guard6(...args); },
        readEligibleRoleUsersResults(...args) { return StaffPolicyIdentityAccessFacts(database).readEligibleRoleUsersResults(...args); },
        readRequestRouteEffect(...args) { return StaffPolicyIdentityAccessFacts(database).readRequestRouteEffect(...args); },
        readRequestRouteHead(...args) { return StaffPolicyOrganizationFacts(database).readRequestRouteHead(...args); },
        async stageNotificationEffect(value: string, companyId: string, userId: string, type: string, id: string, version: number, message: string, now: number) {
          return nativeSystemNotificationStatement(database, companyId, { userId, recordType: type, recordId: id, recordVersion: version, message, kind: 'explicit' }, value, now);
        } };
    return createStaffPolicyApplication({repository, clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, prepare: async (holding) => {
            if (!provided)
                database = (await nativeHoldingResources(holding)).write;
        }, production: process.env.NODE_ENV === 'production', batch: effects => database.batch(effects), policyRead: (key, read) => nativePolicyRead(database, key, read), policyNow: nativePolicyNow, routeChecks: staffRouteChecks});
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
export async function staffPeople(db: SqlDatabase, companyId: string, filters: {
    departmentId?: string;
    levelId?: string;
} = {}) { return invoke(() => application(db).staffPeople(companyId, filters)); }
export async function rosterStaffPeople(db: SqlDatabase, companyId: string, departmentId: string, firstDate: string, lastDate: string) { return invoke(() => application(db).rosterStaffPeople(companyId, departmentId, firstDate, lastDate)); }
export async function activeStaff(db: SqlDatabase, companyId: string, userId: string): Promise<StaffPerson> { return invoke(() => application(db).activeStaff(companyId, userId)); }
export function staffGuard(db: SqlDatabase, key: string, companyId: string, userId: string, step = `staff-${userId}`) { return invokeSync(() => application(db).staffGuard(key, companyId, userId, step)); }
export async function companyAuthority(db: SqlDatabase, actor: Pick<StaffActor, "userId" | "companyId" | "assignmentId" | "role">, roles: string[] | string = "organization.manage") { return invoke(() => application(db).companyAuthority(actor, roles)); }
export function authorityGuard(db: SqlDatabase, key: string, actor: Pick<StaffActor, "userId" | "companyId" | "assignmentId" | "role">, roles: string[] | string = "organization.manage") { return invokeSync(() => application(db).authorityGuard(key, actor, roles)); }
export async function requireCompanyAuthority(db: SqlDatabase, actor: StaffActor, roles?: string[] | string) { return invoke(() => application(db).requireCompanyAuthority(actor, roles)); }
export function reportingChain(people: StaffPerson[], personId: string): StaffPerson[] { return invokeSync(() => purereportingChain(people, personId)); }
export async function eligibleRoleUsers(db: SqlDatabase, scope: RecordScope, role: "hr_admin" | "holding_owner") { return invoke(() => application(db).eligibleRoleUsers(scope, role)); }
export async function requestRoute(db: SqlDatabase, companyId: string, userId: string, kind: "expense" | "leave", excluded: string[] = []): Promise<ApprovalRoute> { return invoke(() => application(db).requestRoute(companyId, userId, kind, excluded)); }
export async function notification(db: SqlDatabase, scope: RecordScope, userId: string, type: string, id: string, version: number, message: string) { return invoke(() => application(db).notification(scope, userId, type, id, version, message)); }
