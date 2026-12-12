import { PP_GUARD_LIFECYCLE_CASE_NOOP, PP_GUARD_LIFECYCLE_CASE_VERSION_CURRENT, PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW, PP_LOCK_LIFECYCLE_CASE_ROW, PP_LOCK_LIFECYCLE_GRANT_ROW, PP_LOCK_LIFECYCLE_PACKAGE_ROW, lifecycleGrantUnassigned, lifecyclePersonUserOk, lifecyclePersonUserSame, lifecyclePositionEngagements, lifecyclePreparationTasks, lifecyclePublishedPackage, lifecycleRevisionByKey, ppLockRows } from './pp-read-tail-r67-native';
import { ppRd25ByIdCompany } from './pp-read-tail-r25-sources';
import { ppRd32TwoColProjection } from './pp-read-tail-r32-sources';
import { nativePpGuard, nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {projectWorkerNativeCommands,requireProjectWorkerNativeCommand,requireProjectWorkerUnit} from '@erpx/people-payroll-server/adapters/project-worker-startup-binding';
import {filterPeopleLifecycleWork} from "@erpx/people-payroll-server/adapters/record-purchases";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/public/purchase-command-boundary";
import {preparePeopleIamCommand} from "@erpx/people-payroll-server/adapters/people-iam-purchases";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {withPeoplePurchasedRead,withPeoplePurchasedCommand,peoplePurchaseControls} from "@erpx/people-payroll-server/adapters/people-purchases";
import {nativeLifecycleNotification} from './native-lifecycle-notification';
import {peopleLifecycleAuditEffects} from '@erpx/workflow-server/public/people-lifecycle-audit-effects';
import {peoplePayrollFinalOwnerProjections as identityaccessFinalOwnerProjections} from "@erpx/identity-access-server/public/people-payroll-final-owner-projections";
const identityaccessFinalSources=identityaccessFinalOwnerProjections();
import {eligibleClearanceOwner} from '@erpx/people-payroll-server/public/retirement-clearance';
import { headers } from 'next/headers';
import { nativeEffectiveGpoRules,nativeEffectiveGpoRulesSystem } from '@erpx/identity-access-server/public/native-position-gpo';
import "server-only";
import { createHash } from "node:crypto";
import type { PoolClient } from "pg";
import { z } from "zod";
import { packageInput, type AccessPackage, type AccessPackageDefinition, type LifecycleCase, type LifecycleInput, type PeopleLifecycleData, type PreparationTask } from "@erpx/people-payroll-ui/lib/people-lifecycle";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { transactionDatabase, type PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { iamActorFromWork, type IamActor } from "@erpx/identity-access-server/public/iam-context";
import { iamCommand, assertIamOwnerTransaction } from "@erpx/identity-access-server/public/iam-transactions";
import { requireFreshMfa } from "@erpx/identity-access-server/public/iam-mfa";
import { grantInput, proposeIamReview } from "@erpx/identity-access-server/public/iam-service";
import {validateIamGrant,insertIamGrant} from '@erpx/identity-access-server/public/iam-grants';
import {organizationGuard} from '@erpx/organization-server/public/organization-graph-guard';
import {validateStaffOrganization} from '@erpx/organization-server/public/organization';
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { lifecycleSettingsInput, rehireInput, type LifecycleGrantFact, type LifecyclePackageRevisionFact, type LifecyclePersonFact } from '@erpx/people-payroll-server/domain/people-lifecycle';
import { createPeopleLifecycleApplication, type PeopleLifecycleRepository, type PeopleLifecyclePorts } from '@erpx/people-payroll-server/application/people-lifecycle';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { peopleLifecycleOrganizationFacts } from '@erpx/organization-server/public/people-lifecycle-facts';
import { peopleLifecycleIdentityAccessFacts } from '@erpx/identity-access-server/public/people-lifecycle-facts';
import { peopleLifecycleWorkflowFacts } from '@erpx/workflow-server/public/people-lifecycle-facts';
export { lifecycleSettingsInput, rehireInput } from '@erpx/people-payroll-server/domain/people-lifecycle';
/** Raw pg clients return JSONB columns as text; parse the fields callers consume as objects. */
function parseJsonField(row: Record<string, unknown>, key: string) { const value = row[key]; if (typeof value === 'string') row[key] = JSON.parse(value); }
function parseDefinition<T>(rows: T[]): T[] { for (const row of rows) parseJsonField(row as Record<string, unknown>, 'definition'); return rows; }
function parseLifecycleCases<T>(rows: T[]): T[] { for (const row of rows) { parseJsonField(row as Record<string, unknown>, 'definition'); parseJsonField(row as Record<string, unknown>, 'review_snapshot'); } return rows; }
function parseFirst<T>(row: T | null): T | null { if (row) { parseJsonField(row as Record<string, unknown>, 'definition'); parseJsonField(row as Record<string, unknown>, 'review_snapshot'); } return row; }
type CalendarTaskResult = { id: string; version: number; status: string; warnings: string[] };
type CalendarTaskConfig = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings?: ReadonlyArray<Readonly<{ origin: string; holdingSlug: string; holdingId: string }>> }>;
function calendarTaskConfig(): CalendarTaskConfig {
    const raw = process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
    if (!raw) throw new ApiError(503, 'NATIVE_CALENDAR_TASK_UNAVAILABLE', 'The native Calendar task service is unavailable.');
    try { return JSON.parse(raw) as CalendarTaskConfig; }
    catch { throw new ApiError(503, 'NATIVE_CALENDAR_TASK_CONFIGURATION_INVALID', 'Calendar task transport is misconfigured.'); }
}
/** Preparation-task completion runs on the native Calendar backend
 * (POST /calendar/tasks, task.complete): the session cookie and the
 * gateway context company/user are forwarded from the current request,
 * the body is forwarded verbatim (zod/Rust defaults materialize the
 * same completion members), and the retained receipt is unwrapped.
 * Any other action fails closed here; there is no TypeScript fallback. */
async function nativeCalendarTaskCommand(actor: WorkContext, input: unknown, key: string): Promise<CalendarTaskResult> {
    if (!input || typeof input !== 'object' || !('action' in input) || input.action !== 'task.complete')
        throw new ApiError(503, 'NATIVE_CALENDAR_TASK_UNAVAILABLE', 'The native Calendar task service is unavailable.');
    const config = calendarTaskConfig();
    const target = config.holdings?.find(holding => holding.holdingSlug === actor.holdingSlug && holding.holdingId === actor.holdingId);
    if (!target) throw new ApiError(503, 'NATIVE_CALENDAR_TASK_AUTHORITY_INVALID', 'The native Calendar task authority is unavailable.');
    const source = await headers();
    const forwarded = new Headers({ host: new URL(target.origin).host, origin: target.origin, accept: 'application/json', 'content-type': 'application/json', 'idempotency-key': key });
    for (const name of ['cookie', 'x-erpx-context-company', 'x-erpx-context-user']) {
        const value = source.get(name);
        if (value) forwarded.set(name, value);
    }
    let response: Response;
    try {
        response = await fetch(`${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/calendar/tasks`, { method: 'POST', headers: forwarded, body: JSON.stringify(input), cache: 'no-store', signal: AbortSignal.timeout(config.timeoutMs) });
    } catch { throw new ApiError(503, 'NATIVE_CALENDAR_TASK_UNAVAILABLE', 'The native Calendar task service is unavailable.'); }
    const payload = await response.json().catch(() => null) as { data?: CalendarTaskResult; error?: { code?: string; message?: string } } | null;
    if (!response.ok || !payload?.data)
        throw new ApiError(response.status, payload?.error?.code ?? 'NATIVE_CALENDAR_TASK_FAILED', payload?.error?.message ?? 'The native Calendar task request failed.');
    const data = payload.data;
    if (typeof data.id !== 'string' || typeof data.version !== 'number' || typeof data.status !== 'string' || !Array.isArray(data.warnings))
        throw new ApiError(503, 'NATIVE_CALENDAR_TASK_RESPONSE_INVALID', 'The native Calendar task response was invalid.');
    return data;
}
function applicationPorts(raw: SqlDatabase, client?: PoolClient, actor?: WorkContext): PeopleLifecyclePorts<SqlStatement> {
    const database = client ? transactionDatabase(client) : raw;
    // Owner-planned effects run on this caller unit (the iam transaction or
    // the raw database), mirroring the stage* ports below. The Company-keyed
    // execute route binds JSON text as TEXT, which Postgres rejects for the
    // jsonb definition columns (42804 -> opaque 503), and commits outside
    // the caller's transaction.
    const ppEffect = async (kind: string, values: unknown[]) => { const result = await nativePpStatement(kind, { db: database }).bind(...values).run(); return { rows: result.results as Record<string, unknown>[], rowCount: result.meta?.changes ?? 0, command: '' }; };
    const repository: PeopleLifecycleRepository<SqlStatement> = { readLegacyCaseForPlacementRow(companyId: string, personId: string) {
            return nativePeoplePayrollReadAll<{ id: string; version: number; status: string; kind: LifecycleCase["kind"]; effective_at: number; branch_id: string | null; department_id: string | null }>('people_payroll_rd_lifecycle_legacy_case_row', [companyId, personId], database).then(result => result.results[0] ?? null);
        },
        readPeopleLifecycleDataPositions(...args) { return peopleLifecycleOrganizationFacts(database, client).readPeopleLifecycleDataPositions(...args); },
        readPeopleLifecycleDataAllPackages(companyId: string) {
            return nativePeoplePayrollReadAll<AccessPackage>('people_payroll_rd_lifecycle_access_packages', [companyId], database).then(result => ({ ...result, results: parseDefinition(result.results) }));
        },
        readPeopleLifecycleDataCases(...args) { return peopleLifecycleIdentityAccessFacts(database, client).readPeopleLifecycleDataCases(...args).then(result => ({ ...result, results: parseLifecycleCases(result.results) })); },
        readPeopleLifecycleDataTasks(companyId: string, hrView: boolean) {
            return lifecyclePreparationTasks<PreparationTask>(database, companyId, hrView);
        },
        readPeopleLifecycleDataSettings(companyId: string) {
            return nativePeoplePayrollReadAll<{ version: number; definition: Omit<{ version: number; itAssigneeId: string | null; onboardingTasks: string[]; offboardingTasks: string[] }, "version"> }>('people_payroll_rd_lifecycle_settings', [companyId], database).then(result => parseFirst(result.results[0] ?? null));
        },
        readPeopleLifecycleDataRoster(companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) {
            return nativePeoplePayrollReadAll<PeopleLifecycleData["roster"][number]>('people_payroll_rd_lifecycle_roster', [companyId, branchId, branchId2, departmentId, departmentId2], database);
        },
        readPeopleLifecycleDataPreparation(...args) { return peopleLifecycleIdentityAccessFacts(database, client).readPeopleLifecycleDataPreparation(...args); },
        readPeopleLifecycleDataGpoAccounts(...args) { return peopleLifecycleIdentityAccessFacts(database, client).readPeopleLifecycleDataGpoAccounts(...args); },
        readPeopleLifecycleDataGpoJobs(companyId: string) {
            return nativePeoplePayrollReadAll<{
                position_id: string;
                person_id: string;
                engagement_id: string | null;
                account_id: string | null;
                status: string;
                connection_id: string;
                rule_id: string;
            }>('people_payroll_rd_lifecycle_gpo_jobs', [companyId], database);
        },
        readPeopleLifecycleDataManagers(companyId: string) {
            return nativePeoplePayrollReadAll<{ id: string; name: string }>('people_payroll_rd_lifecycle_active_people', [companyId], database);
        },
        readPeopleLifecycleDataNodes(...args) { return peopleLifecycleOrganizationFacts(database, client).readPeopleLifecycleDataNodes(...args); },
        readPeopleLifecycleDataClearanceOwners(...args) { return peopleLifecycleIdentityAccessFacts(database, client).readPeopleLifecycleDataClearanceOwners(...args); },
        readPackageImpactPositions(...args) { return peopleLifecycleOrganizationFacts(database, client).readPackageImpactPositions(...args); },
        readPackageImpactPeople(companyId: string, id: string) {
            return nativePeoplePayrollReadAll<{ id: string; version: number; legal_name: string }>('people_payroll_rd_lifecycle_package_engagements', [companyId, id], database);
        },
        readPackageImpactSnapshots(companyId: string, id: string) {
            return nativePeoplePayrollReadAll<{ definition: AccessPackageDefinition }>('people_payroll_rd_lifecycle_package_revisions', [companyId, id], database).then(result => ({ ...result, results: parseDefinition(result.results) }));
        },
        readPreviewPackageCurrent(companyId: string, id: string) {
            return nativePeoplePayrollReadAll<{ version: number; definition: AccessPackageDefinition }>('people_payroll_rd_lifecycle_package_row', [companyId, id], database).then(result => parseFirst(result.results[0] ?? null));
        },
        readEngagementRow(engagementId: string, personId: string, companyId: string) {
            return nativePeoplePayrollReadAll<{ id: string; person_id: string; version: number; branch_id: string | null; department_id: string | null; position_id: string | null; level_id: string | null; manager_person_id: string | null; job_title: string; status: string; legal_name: string; user_id: string | null; person_status: string; start_date: string; end_date: string | null }>('people_payroll_rd_lifecycle_engagement_person', [engagementId, personId, companyId], database).then(result => result.results[0] ?? null);
        },
        readLinkedAccountsEffect(...args) { return peopleLifecycleIdentityAccessFacts(database, client).readLinkedAccountsEffect(...args); },
        readPreviewLifecyclePosition(...args) { return peopleLifecycleOrganizationFacts(database, client).readPreviewLifecyclePosition(...args); },
        readPreviewLifecycleRecommendedPay(...args) { return peopleLifecycleOrganizationFacts(database, client).readPreviewLifecycleRecommendedPay(...args); },
        readPreviewLifecycleRecommendedLeave(...args) { return peopleLifecycleOrganizationFacts(database, client).readPreviewLifecycleRecommendedLeave(...args); },
        readPreviewLifecycleRevision(companyId: string, package_id: string, revision: number | null) {
            return nativePeoplePayrollReadAll<{ definition: AccessPackageDefinition }>('people_payroll_rd_lifecycle_revision_definition', [companyId, package_id, revision], database).then(result => parseFirst(result.results[0] ?? null));
        },
        readPreviewLifecycleEffect(companyId: string, positionId: string | null) {
            return nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_lifecycle_position_task', [companyId, positionId], database).then(result => result.results[0] ?? null);
        },
        readPreviewLifecycleOld(...args) { return peopleLifecycleIdentityAccessFacts(database, client).readPreviewLifecycleOld(...args); },
        readSaveLifecycleCurrent(id: string, companyId: string) {
            return nativePeoplePayrollReadAll<LifecycleCase>('people_payroll_rd_lifecycle_case_row', [companyId, id], database).then(result => parseFirst(result.results[0] ?? null));
        },
        readSaveLifecycleEffect(companyId: string, engagementId: string, value: string) {
            return nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_lifecycle_active_case', [companyId, engagementId, value], database).then(result => result.results[0] ?? null);
        },
        readSaveLifecycleEffect2(...args) { return peopleLifecycleIdentityAccessFacts(database, client).readSaveLifecycleEffect2(...args); },
        readSaveLifecycleBinding(companyId: string, positionId: string) {
            return nativePeoplePayrollReadAll<{ package_id: string; revision: number }>('people_payroll_rd_lifecycle_position_package', [companyId, positionId], database).then(result => result.results[0] ?? null);
        },
        readSaveLifecyclePosition(...args) { return peopleLifecycleOrganizationFacts(database, client).readSaveLifecyclePosition(...args); },
        guard31(key: string, value: "legacy-case-version", id: string, companyId: string, personId: string, version: number) {
            return nativePpGuard("pp_guard_lifecycle_legacy_case", key, value, [id, companyId, personId, version]);
        },
        stageSaveLifecycleEffect(now: number, id: string, companyId: string) {
            return nativePpStatement('people_lifecycle_stmt_1')
                .bind(now, id, companyId);
        },
        stageSaveLifecycleEffect2(...args) { return peopleLifecycleIdentityAccessFacts(database, client).stageSaveLifecycleEffect2(...args); },
        stageSaveLifecycleEffect3(...args) { return peopleLifecycleIdentityAccessFacts(database, client).stageSaveLifecycleEffect3(...args); },
        stageSaveLifecycleEffect4(now: number, companyId: string, id: string) {
            return nativePpStatement('people_lifecycle_stmt_2')
                .bind(now, companyId, id);
        },
        ...peopleLifecycleAuditEffects(database),
        guard37(key: string, value: "case-version", value2: (string | number)[], current: boolean) {
            return current
                ? nativePpGuard(PP_GUARD_LIFECYCLE_CASE_VERSION_CURRENT, key, value, value2)
                : nativePpGuard(PP_GUARD_LIFECYCLE_CASE_NOOP, key, value, value2);
        },
        stageSaveLifecycleEffect6(id: string, companyId: string, personId: string, engagementId: string, kind: "onboarding" | "transfer" | "offboarding" | "suspend", state: "draft" | "scheduled" | "pending_review" | "waiting_it", version: number, effectiveAt: number, value: string | null, value2: number | null, value3: string, userId: string, now: number) {
            return nativePpStatement('people_lifecycle_stmt_3')
                .bind(id, companyId, personId, engagementId, kind, state, version, effectiveAt, value, value2, value3, userId, now);
        },
        stageSaveLifecycleEffect7(value: string, assignmentId: string, value2: "legacy" | "placement", id: string) {
            return nativePpStatement('people_lifecycle_stmt_4')
                .bind(value, assignmentId, value2, id);
        },
        guard40(...args) { return peopleLifecycleIdentityAccessFacts(database, client).guard40(...args); },
        stageSaveLifecycleEffect8(companyId: string, personId: string, id: string, effectiveAt: number) {
            return nativePpStatement('people_lifecycle_stmt_5')
                .bind(companyId, personId, id, effectiveAt);
        },
        guard42(key: string, value: "prepared-package", companyId: string, value2: string, package_id: string, revision: number) {
            return nativePpGuard("pp_guard_lifecycle_position_package", key, value, [companyId, value2, package_id, revision]);
        },
        stageSaveLifecycleEffect9(value: "retirement" | "other", id: string, companyId: string) { return nativePpStatement('people_lifecycle_stmt_6').bind(value, id, companyId); },
        readSaveLifecycleSettings(companyId: string) {
            return nativePeoplePayrollReadAll<{ definition: PeopleLifecycleData["settings"] }>('people_payroll_rd_lifecycle_settings_definition', [companyId], database).then(result => parseFirst(result.results[0] ?? null));
        },
        readSaveLifecycleManager(engagementId: string, companyId: string) { return nativePeoplePayrollReadAll<{ user_id: string | null }>('people_payroll_rd_lifecycle_manager_user', [engagementId, companyId], database).then(result => result.results[0] ?? null); },
        guard46(...args) { return peopleLifecycleIdentityAccessFacts(database, client).guard46(...args); },
        stageSaveLifecycleEffect10(taskId: string, companyId: string, id: string, value: string, owner: string | null, now: number, value2: boolean, lastWorkingDate: string | null, kind: "equipment" | "directory" | "handover" | "payroll" | "finance" | "hr", kind2: "equipment" | "directory" | "handover" | "payroll" | "finance" | "hr") { return nativePpStatement('people_lifecycle_stmt_7').bind(taskId, companyId, id, value, owner, now, value2, lastWorkingDate, kind, kind2); },
        stageSaveLifecycleEffect11: async (value: string, companyId: string, owner: string, taskId: string, value2: string, now: number) => {
            if (!actor) throw new Error('LIFECYCLE_NOTIFICATION_ACTOR_REQUIRED');
            return nativeLifecycleNotification(database, actor, { value, companyId, owner, taskId, value2, now });
        },
        stageSaveLifecycleEffect12(value: string, companyId: string, id: string, title: string, value2: string | null, now: number, privileged: boolean) {
            return nativePpStatement('people_lifecycle_stmt_8')
                .bind(value, companyId, id, title, value2, now, privileged);
        },
        readCancelLifecycleRow(companyId: string, id: string) {
            return nativePeoplePayrollReadAll<LifecycleCase>('people_payroll_rd_lifecycle_case_row', [companyId, id], database).then(result => parseFirst(result.results[0] ?? null));
        },
        guard51(key: string, value: "case-version", id: string, companyId: string, expectedVersion: number) {
            return nativePpGuard("pp_guard_lifecycle_open_case", key, value, [id, companyId, expectedVersion]);
        },
        stageCancelLifecycleEffect(now: number, id: string) {
            return nativePpStatement('people_lifecycle_stmt_9')
                .bind(now, id);
        },
        stageCancelLifecycleEffect2(now: number, id: string) {
            return nativePpStatement('people_lifecycle_stmt_10')
                .bind(now, id);
        },
        stageCancelLifecycleEffect3(...args) { return peopleLifecycleIdentityAccessFacts(database, client).stageCancelLifecycleEffect3(...args); },
        stageCancelLifecycleEffect4(...args) { return peopleLifecycleIdentityAccessFacts(database, client).stageCancelLifecycleEffect4(...args); },
        stageCancelLifecycleEffect5(id: string) {
            return nativePpStatement('people_lifecycle_stmt_11')
                .bind(id);
        },
        readPeopleLifecycleWorkReviews(...args) { return peopleLifecycleIdentityAccessFacts(database, client).readPeopleLifecycleWorkReviews(...args); },
        readPeopleLifecycleWorkOperations(companyId: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                status: string;
                definition: {
                    reason: string;
                    action: {
                        kind: string;
                    };
                };
                last_error: string | null;
                updated_at: number;
                created_by: string;
            }>('people_payroll_rd_lifecycle_directory_operations', [companyId], database).then(result => ({ ...result, results: parseDefinition(result.results) }));
        },
        readCreateRehireEngagementOld(companyId: string, engagementId: string, personId: string) {
            return nativePeoplePayrollReadAll<{ version: number; status: string; person_status: string; branch_id: string | null; department_id: string | null; worker_type: string; employment_type: string; currency: string }>('people_payroll_rd_lifecycle_engagement_status', [companyId, engagementId, personId], database).then(result => result.results[0] ?? null);
        },
        readCreateRehireEngagementPosition(...args) { return peopleLifecycleOrganizationFacts(database, client).readCreateRehireEngagementPosition(...args); },
        guard61(key: string, value: "new-engagement", companyId: string, personId: string) {
            return nativePpGuard("pp_guard_engagement_active_for_person", key, value, [companyId, personId]);
        },
        stageCreateRehireEngagementEffect(id: string, personId: string, companyId: string, value: string | null, value2: string | null, positionId: string, level_id: string, worker_type: string, employment_type: string, startDate: string, title: string, currency: string, userId: string, now: number, now2: number) {
            return nativePpStatement('people_lifecycle_stmt_12')
                .bind(id, personId, companyId, value, value2, positionId, level_id, worker_type, employment_type, startDate, title, currency, userId, now, now2);
        },
        stageCreateRehireEngagementEffect2(now: number, companyId: string, personId: string) {
            return nativePpStatement('people_lifecycle_stmt_13')
                .bind(now, companyId, personId);
        },
        guard64(key: string, value: "settings-version", companyId: string, expectedVersion: number) {
            return nativePpGuard("pp_guard_lifecycle_settings_version", key, value, [companyId, expectedVersion]);
        },
        guard65(...args) { return peopleLifecycleIdentityAccessFacts(database, client).guard65(...args); },
        stageSaveLifecycleSettingsEffect(companyId: string, value: number, value2: string) {
            return nativePpStatement('people_lifecycle_stmt_14')
                .bind(companyId, value, value2);
        },
        stageSaveLifecycleSettingsEffect2(itAssigneeId: string | null, companyId: string) {
            return nativePpStatement('people_lifecycle_stmt_15')
                .bind(itAssigneeId, companyId);
        },
        applyValidatePackageEffect(...args) { return peopleLifecycleIdentityAccessFacts(database, client).applyValidatePackageEffect(...args); },
        readValidatePackagerole(...args) { return peopleLifecycleIdentityAccessFacts(database, client).readValidatePackagerole(...args).then(result => { result.rows?.forEach((row: { scopes_json?: unknown }) => parseJsonField(row, 'scopes_json')); return result; }); },
        applyValidatePackageEffect2(...args) { return peopleLifecycleOrganizationFacts(database, client).applyValidatePackageEffect2(...args); },
        applyValidatePackageEffect3(...args) { return peopleLifecycleIdentityAccessFacts(database, client).applyValidatePackageEffect3(...args); },
        applyValidatePackageEffect4(...args) { return peopleLifecycleIdentityAccessFacts(database, client).applyValidatePackageEffect4(...args); },
        readSavePackagecurrent(companyId: unknown, id: unknown) { return ppLockRows<AccessPackage>(PP_LOCK_LIFECYCLE_PACKAGE_ROW, [companyId, id], database, String(companyId ?? '')).then(result => ({ rows: parseDefinition(result.rows), rowCount: result.rowCount })); },
        applySavePackageEffect(companyId: unknown, id: unknown, version: unknown, revision: unknown, value: unknown) { return ppEffect('people_lifecycle_stmt_16', [companyId, id, version, revision, value]); },
        applySavePackageEffect2(companyId: unknown, id: unknown, revision: unknown, value: unknown, userId: unknown, value2: unknown) { return ppEffect('people_lifecycle_stmt_17', [companyId, id, revision, value, userId, value2]); },
        applySavePackageEffect3(companyId: unknown, id: unknown, revision: unknown) { return ppEffect('people_lifecycle_stmt_18', [companyId, id, revision]); },
        applyLifecycleOutboxEffect(...args) { return peopleLifecycleWorkflowFacts(database, client).applyLifecycleOutboxEffect(...args); },
        readBindPositionPackageposition(...args) { return peopleLifecycleOrganizationFacts(database, client).readBindPositionPackageposition(...args); },
        readBindPositionPackagepkg(companyId: unknown, packageId: unknown, revision: unknown) { return lifecyclePublishedPackage<LifecyclePackageRevisionFact>(database, companyId, packageId, revision).then(result => ({ ...result, rows: parseDefinition(result.rows) })); },
        readBindPositionPackagepeople(companyId: unknown, id: unknown) { return lifecyclePositionEngagements<LifecyclePersonFact>(database, companyId, id); },
        applyBindPositionPackageEffect(companyId: unknown, id: unknown, packageId: unknown, revision: unknown) { return ppEffect('people_lifecycle_stmt_19', [companyId, id, packageId, revision]); },
        applyBindPositionPackageEffect2(...args) { return peopleLifecycleOrganizationFacts(database, client).applyBindPositionPackageEffect2(...args); },
        applyBindPositionPackageEffect3(companyId: unknown, id: unknown, value: unknown) { return ppEffect('people_lifecycle_stmt_20', [companyId, id, value]); },
        readRequestLifecycleAccessrow(companyId: unknown, id: unknown) { return ppLockRows<LifecycleCase>(PP_LOCK_LIFECYCLE_CASE_ROW, [companyId, id], database, String(companyId ?? '')).then(result => ({ rows: parseLifecycleCases(result.rows), rowCount: result.rowCount })); },
        applyRequestLifecycleAccessEffect(...args) { return peopleLifecycleIdentityAccessFacts(database, client).applyRequestLifecycleAccessEffect(...args); },
        readRequestLifecycleAccessdefinition(companyId: unknown, package_id: unknown, package_revision: unknown) { return lifecycleRevisionByKey<LifecyclePackageRevisionFact>(database, companyId, package_id, package_revision).then(result => ({ ...result, rows: parseDefinition(result.rows) })); },
        applyRequestLifecycleAccessEffect2(grantId: unknown, companyId: unknown, id: unknown, userId: unknown, index: unknown, value: unknown, id2: unknown) { return ppEffect('people_lifecycle_stmt_21', [grantId, companyId, id, userId, index, value, id2]); },
        applyRequestLifecycleAccessEffect3(id: unknown, value: unknown) { return ppEffect('people_lifecycle_stmt_22', [id, value]); },
        readApplyLifecycleReviewrow(companyId: unknown, caseId: unknown) { return ppLockRows<LifecycleCase>(PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW, [companyId, caseId], database, String(companyId ?? '')).then(result => ({ rows: parseLifecycleCases(result.rows), rowCount: result.rowCount })); },
        applyApplyLifecycleReviewEffect(id: unknown, value: unknown) { return ppEffect('people_lifecycle_stmt_23', [id, value]); },
        applyApplyLifecycleReviewEffect2(...args) { return peopleLifecycleIdentityAccessFacts(database, client).applyApplyLifecycleReviewEffect2(...args); },
        applyApplyLifecycleReviewEffect3(...args) { return peopleLifecycleIdentityAccessFacts(database, client).applyApplyLifecycleReviewEffect3(...args); },
        applyApplyLifecycleReviewEffect4(companyId: unknown, person_id: unknown, userId: unknown) { return lifecyclePersonUserSame<{
            same: boolean;
            ok: boolean;
        }>(database, companyId, person_id, userId); },
        applyApplyLifecycleReviewEffect5(...args) { return peopleLifecycleIdentityAccessFacts(database, client).applyApplyLifecycleReviewEffect5(...args); },
        readApplyLifecycleReviewg(grantId: unknown, companyId: unknown, id: unknown) { return ppLockRows<LifecycleGrantFact>(PP_LOCK_LIFECYCLE_GRANT_ROW, [grantId, companyId, id], database, String(companyId ?? '')).then(result => ({ rows: parseDefinition(result.rows), rowCount: result.rowCount })); },
        applyApplyLifecycleReviewEffect6(companyId: unknown, person_id: unknown, userId: unknown) { return lifecyclePersonUserOk<{
            same: boolean;
            ok: boolean;
        }>(database, companyId, person_id, userId); },
        applyApplyLifecycleReviewEffect7(...args) { return peopleLifecycleIdentityAccessFacts(database, client).applyApplyLifecycleReviewEffect7(...args); },
        applyApplyLifecycleReviewEffect8(id: unknown, assignment: unknown) { return ppEffect('people_lifecycle_stmt_24', [id, assignment]); },
        applyApplyLifecycleReviewEffect9(id: unknown) { return lifecycleGrantUnassigned<Record<string, unknown>>(database, id); },
        applyApplyLifecycleReviewEffect10(id: unknown, value: unknown) { return ppEffect('people_lifecycle_stmt_25', [id, value]); } };
    return { repository, clock: { now: Date.now }, ids: { newId: () => crypto.randomUUID() }, authorize: requirePermission, commands: projectWorkerNativeCommands(database), digest: value => createHash('sha256').update(JSON.stringify(value)).digest('hex'), grantInput, iamCommand: (actor, key, operation, input, permission, run) => fromNative(() => iamCommand(raw as PostgresDatabase, actor, key, operation, input, permission, c => run(applicationPorts(raw, c)),c=>preparePeopleIamCommand(c,actor,key,operation,input))), effectiveGpoRules: actor => fromNative(async () => { if (!actor.holdingId) throw new ApiError(503, 'NATIVE_POSITION_GPO_REQUIRED', 'GPO rules require a Holding context.'); let incoming: Headers | undefined; try { incoming = await headers(); } catch { /* no request scope: jobs/tests have no session cookie to forward, so the Holding route can only fail 401; the caller has already authorized the actor, so read through the loopback Company-keyed system route instead (native-notification-statement pattern) */ } return incoming ? nativeEffectiveGpoRules(incoming, actor.holdingId, actor.companyId) : nativeEffectiveGpoRulesSystem(actor.companyId); }), eligibleClearanceOwner: (...args) => fromNative(() => eligibleClearanceOwner(database, ...args)), iamActorFromWork: (...args) => iamActorFromWork(...args), requireFreshMfa: (...args) => fromNative(() => requireFreshMfa(...args)), validateIamGrant: (...args) => fromNative(() => validateIamGrant(client!, ...args)), insertIamGrant: (...args) => fromNative(() => insertIamGrant(client!, ...args)), proposeIamReview: (...args) => fromNative(() => proposeIamReview(client!, ...args)), organizationGuard: (...args) => fromNative(() => organizationGuard(database, ...args)), validateStaffOrganization: (...args) => fromNative(() => validateStaffOrganization(database, ...args)), calendarCommand: (actor, input, key) => fromNative(() => nativeCalendarTaskCommand(actor, input, key)) };
}
async function fromNative<Result>(run: () => Promise<Result> | Result): Promise<Result> { try {
    return await run();
}
catch (error) {
    if (error instanceof ApiError)
        throw new BusinessRuleError(error.status, error.code, error.message);
    throw error;
} }
async function invoke<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
export async function peopleLifecycleData(raw: SqlDatabase, actor: WorkContext) {
 const data=hasPermission(actor,"people.manage")?await withPeoplePurchasedRead(actor,"people.lifecycle",(tx,current)=>invoke(()=>createPeopleLifecycleApplication(applicationPorts(tx)).peopleLifecycleData(current)),"people.manage",raw):await withPeoplePurchasedRead(actor,"foundation.identity",(tx,current)=>invoke(()=>createPeopleLifecycleApplication(applicationPorts(tx)).peopleLifecycleData(current)),undefined,raw);
 return {...data,purchases:await peoplePurchaseControls(actor,raw)};
}
export async function previewPackage(db: SqlDatabase, actor: WorkContext, input: z.infer<typeof packageInput>) { return withPeoplePurchasedRead(actor,"foundation.identity",(tx,current)=>invoke(() => createPeopleLifecycleApplication(applicationPorts(tx)).previewPackage(current, input)),"iam.directory.manage",db); }
export async function savePackage(db: PostgresDatabase, actor: WorkContext, input: z.infer<typeof packageInput>, key: string, publish: boolean, token?: string) { return invoke(() => createPeopleLifecycleApplication(applicationPorts(db)).savePackage(actor, input, key, publish, token)); }
export async function bindPositionPackage(db: PostgresDatabase, actor: WorkContext, input: {
    positionId: string;
    packageId: string;
    revision: number;
    expectedVersion: number;
    previewToken?: string;
}, key: string, previewOnly = false) { return invoke(() => createPeopleLifecycleApplication(applicationPorts(db)).bindPositionPackage(actor, input, key, previewOnly)); }
export async function previewLifecycle(raw: SqlDatabase, actor: WorkContext, input: LifecycleInput, placementOnly = false) { return withPeoplePurchasedRead(actor,"people.lifecycle",(tx,current)=>invoke(()=>createPeopleLifecycleApplication(applicationPorts(tx)).previewLifecycle(current,input,placementOnly)),"people.manage",raw); }
export async function saveLifecycle(db: SqlDatabase, actor: WorkContext, input: LifecycleInput, key: string, submit: boolean, token?: string, placementOnly = false, supersedeLegacyCase?: {
    id: string;
    expectedVersion: number;
}) { return withPeoplePurchasedCommand(actor,{key,operation:submit?"people.lifecycle.submit":"people.lifecycle.draft",capability:"people.lifecycle",purpose:["offboarding","suspend"].includes(input.kind)?"settle-existing":"new-work",permission:"people.manage",resultKind:"lifecycle",target:{kind:"engagement",id:input.engagementId}},tx=>invoke(()=>createPeopleLifecycleApplication(applicationPorts(tx,undefined,actor)).saveLifecycle(actor,input,key,submit,token,placementOnly,supersedeLegacyCase)),db); }
export async function cancelLifecycle(db: SqlDatabase, actor: WorkContext, id: string, expectedVersion: number, key: string) { return withPeoplePurchasedCommand(actor,{key,operation:"people.lifecycle.cancel",capability:"people.lifecycle",purpose:"settle-existing",permission:"people.manage",target:{kind:"lifecycle",id}},tx=>invoke(()=>createPeopleLifecycleApplication(applicationPorts(tx)).cancelLifecycle(actor,id,expectedVersion,key)),db); }
export async function requestLifecycleAccess(db: PostgresDatabase, actor: WorkContext, id: string, version: number, key: string) { return invoke(() => createPeopleLifecycleApplication(applicationPorts(db)).requestLifecycleAccess(actor, id, version, key)); }
export async function applyLifecycleReview(c: PoolClient, actor: IamActor, kind: string, p: Record<string, unknown>, decision: "approve" | "reject" = "approve") { if(await peoplePackageEnforcementMode()!=="disabled")assertIamOwnerTransaction(c); return invoke(() => createPeopleLifecycleApplication(applicationPorts(undefined!, c)).applyLifecycleReview(actor, kind, p, decision)); }
export async function peopleLifecycleWork(db: SqlDatabase, actor: WorkContext) { return filterPeopleLifecycleWork(db,actor,await invoke(() => createPeopleLifecycleApplication(applicationPorts(db)).peopleLifecycleWork(actor))); }
export async function createRehireEngagement(db: SqlDatabase, actor: WorkContext, input: z.infer<typeof rehireInput>, key: string) { return withPeoplePurchasedCommand(actor,{key,operation:"people.lifecycle.rehire",capability:"people.lifecycle",purpose:"new-work",permission:"people.manage",target:{kind:"engagement",id:input.engagementId}},tx=>invoke(()=>createPeopleLifecycleApplication(applicationPorts(tx)).createRehireEngagement(actor,input,key)),db); }
export async function saveLifecycleSettings(db: SqlDatabase, actor: WorkContext, input: z.infer<typeof lifecycleSettingsInput>, key: string) { return withPeoplePurchasedCommand(actor,{key,operation:"people.lifecycle.settings",capability:"people.lifecycle",purpose:"new-work",permission:"organization.manage"},tx=>invoke(()=>createPeopleLifecycleApplication(applicationPorts(tx)).saveLifecycleSettings(actor,input,key)),db); }
export async function completePreparationTask(db: PostgresDatabase, actor: WorkContext, id: string, version: number, key: string) { return invoke(() => createPeopleLifecycleApplication(applicationPorts(db)).completePreparationTask(actor, id, version, key)); }

/** Original HR-only placement; the caller cannot select an access recipe. */
export async function previewProjectWorkerPlacementOwned(database:SqlDatabase,actor:WorkContext,input:LifecycleInput){requireProjectWorkerUnit(database,actor);return invoke(()=>createPeopleLifecycleApplication(applicationPorts(database)).previewLifecycle(actor,input,true));}
export async function submitProjectWorkerPlacementOwned(database:SqlDatabase,actor:WorkContext,input:LifecycleInput,key:string,token:string){requireProjectWorkerNativeCommand(database,actor,key,'people.lifecycle.submit');return invoke(()=>createPeopleLifecycleApplication(applicationPorts(database,undefined,actor)).saveLifecycle(actor,input,key,true,token,true));}
export async function cancelProjectWorkerPlacementOwned(database:SqlDatabase,actor:WorkContext,id:string,expectedVersion:number,key:string){requireProjectWorkerUnit(database,actor);return invoke(()=>createPeopleLifecycleApplication(applicationPorts(database)).cancelLifecycle(actor,id,expectedVersion,key));}
