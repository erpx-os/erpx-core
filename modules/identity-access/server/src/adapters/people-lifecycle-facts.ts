import { nativeIdentityWrite } from '@erpx/identity-access-server/public/native-identity-write';
import {planIdentityControlRead, planIdentityGuard, planIdentityStatement} from './native-control-read-plan';
import { nativePrepare } from '@erpx/identity-access-server/public/native-identity-write';
import {identityLifecycleCases,identityLifecycleClearanceOwners,identityLifecycleLinkedAccounts,identityLifecyclePreparation} from '@erpx/people-payroll-server/public/iam-subject-facts';
import "server-only";
import type { PoolClient, QueryResult } from "pg";
import { type LifecycleCase, type LifecycleCaseStatus, type PeopleLifecycleData } from "@erpx/people-payroll-ui/lib/people-lifecycle";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeAll, executeNativeFirst, executeNativeQuery } from "@erpx/platform-runtime-server/public/native-plan";
import { type LifecycleRoleFact } from '@erpx/people-payroll-server/public/people-lifecycle-contract';
export function peopleLifecycleIdentityAccessFacts(database: SqlDatabase, client?: PoolClient) {
    return {
        readPeopleLifecycleDataCases(companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null, hrView: boolean) {
            return identityLifecycleCases<LifecycleCase | LifecycleCaseStatus>(database, companyId, branchId, branchId2, departmentId, departmentId2, hrView);
        },
        readPeopleLifecycleDataPreparation(now: number, companyId: string) {
            return identityLifecyclePreparation<{
                engagement_id: string;
                position_id: string | null;
                package_id: string;
                package_revision: number;
                active: boolean;
                status: string | null;
                pending: boolean;
            }>(database, now, companyId);
        },
        async readPeopleLifecycleDataGpoAccounts(companyId: string) {
            const plan = await planIdentityControlRead('pc_lifecycle_gpo_accounts', [companyId]);
            return executeNativeAll<{
                person_id: string;
                connection_id: string;
                external_id: string;
            }>(database, plan);
        },
        readPeopleLifecycleDataClearanceOwners(companyId: string, now: number) {
            return identityLifecycleClearanceOwners<NonNullable<PeopleLifecycleData["clearanceOwners"]>[number]>(database, companyId, now);
        },
        readLinkedAccountsEffect(companyId: string, personId: string, companyId2: string, personId2: string, companyId3: string, activeOnly: boolean, value: "local" | "univention" | "active_directory" | null, value2: "local" | "univention" | "active_directory" | null, value3: string | null) {
            return identityLifecycleLinkedAccounts<{
                user_id: string;
            }>(database, companyId, personId, companyId2, personId2, companyId3, activeOnly, value, value2, value3);
        },
        async readPreviewLifecycleOld(companyId: string, companyId2: string, personId: string) {
            const plan = await planIdentityControlRead('pc_lifecycle_preview_assignments', [companyId, companyId2, personId]);
            return executeNativeAll<{
                id: string;
                role: string;
                source: string;
                version: number;
            }>(database, plan);
        },
        async readSaveLifecycleEffect2(companyId: string, companyId2: string, personId: string) {
            const plan = await planIdentityControlRead('pc_protected_person_owner', [companyId, companyId2, personId]);
            return executeNativeFirst(database, plan);
        },
        stageSaveLifecycleEffect2(now: number, id: string) {
            return planIdentityStatement(database, 'pc_lifecycle_revoke_case_assignments', [now, id]);
        },
        stageSaveLifecycleEffect3(companyId: string, id: string) {
            return nativePrepare("w_9a1fec78b9d4")
                .bind(companyId, id);
        },
        guard40(key: string, value: "protected-person", companyId: string, personId: string, userId: string, companyId2: string, companyId3: string, personId2: string) {
            return planIdentityGuard(database, companyId, key, value, 'pc_protected_person_guard', [
                companyId,
                personId,
                userId,
                companyId2,
                companyId3,
                personId2,
            ]);
        },
        guard46(key: string, value: string, companyId: string, owner: string, value2: string | null, value3: string | null, kind: "equipment" | "directory" | "handover" | "payroll" | "finance" | "hr") { return planIdentityGuard(database, companyId, key, value, 'pc_assignment_lifecycle_clearance', [companyId, owner, value2, value3, kind]); },
        stageCancelLifecycleEffect3(now: number, id: string) {
            return planIdentityStatement(database, 'pc_lifecycle_revoke_case_assignments', [now, id]);
        },
        stageCancelLifecycleEffect4(id: string) {
            return planIdentityStatement(database, 'pc_lifecycle_fail_review_case', [id]);
        },
        async readPeopleLifecycleWorkReviews(companyId: string) {
            const plan = await planIdentityControlRead('pc_lifecycle_work_reviews', [companyId]);
            return executeNativeAll<{
                id: string;
                reason: string;
                created_at: number;
            }>(database, plan);
        },
        guard65(key: string, value: "it-assignee", itAssigneeId: string | null, companyId: string, itAssigneeId2: string | null) {
            return planIdentityGuard(database, companyId, key, value, 'pc_lifecycle_directory_guard', [itAssigneeId, companyId, itAssigneeId2]);
        },
        async applyValidatePackageEffect(companyId: unknown, id: unknown) { const plan = await planIdentityControlRead('pc_um_group_lifecycle', [companyId, id]); return executeNativeQuery<QueryResult<Record<string, unknown>>>(client!, plan); },
        async readValidatePackagerole(companyId: unknown, roleId: unknown) { const plan = await planIdentityControlRead('pc_lifecycle_role_revision', [companyId as string, roleId as string]); return executeNativeQuery<QueryResult<LifecycleRoleFact>>(client!, plan); },
        async applyValidatePackageEffect3(companyId: unknown, connectionId: unknown, account: unknown) { const plan = await planIdentityControlRead('pc_lifecycle_connection_probe', [companyId as string, connectionId as string, account as string]); return executeNativeQuery<QueryResult<Record<string, unknown>>>(client!, plan); },
        applyValidatePackageEffect4(connectionId: unknown, id: unknown) { const plan = planIdentityControlRead('pc_lifecycle_group_probe', [connectionId as string, id as string]); return plan.then(planned => executeNativeQuery<QueryResult<Record<string, unknown>>>(client!, planned)); },
        applyRequestLifecycleAccessEffect(companyId: unknown, id: unknown) { const plan = planIdentityControlRead('pc_lifecycle_review_case_probe', [companyId as string, id as string]); return plan.then(planned => executeNativeQuery<QueryResult<Record<string, unknown>>>(client!, planned)); },
        applyApplyLifecycleReviewEffect2(id: unknown, value: unknown) { const plan = planIdentityControlRead('pc_lifecycle_revoke_case_assignments_pg', [id, value]); return plan.then(planned => executeNativeQuery(client!, planned)); },
        applyApplyLifecycleReviewEffect3(companyId: unknown, id: unknown) { return nativeIdentityWrite("w_569a11c3d974", [companyId, id]); },
        applyApplyLifecycleReviewEffect5(userId: unknown, created_by: unknown, companyId: unknown) { const plan = planIdentityControlRead('pc_same_person_query', [userId as string, created_by as string, companyId as string]); return plan.then(planned => executeNativeQuery<QueryResult<{ same: boolean }>>(client!, planned)); },
        applyApplyLifecycleReviewEffect7(assignment: unknown, effective_at: unknown) { return nativeIdentityWrite("w_5d80557e76ba", [assignment, effective_at]); } };
}
