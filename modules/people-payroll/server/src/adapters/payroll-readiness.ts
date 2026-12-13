import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import { payrollContractorCount, payrollPendingTimeCount } from './pp-read-tail-r26-native';
import { PP_GUARD_READINESS_ADVANCE_REPAYMENT, PP_GUARD_READINESS_ENGAGEMENT_VERSION, PP_GUARD_READINESS_PAY_GROUP_VERSION, PP_GUARD_READINESS_RUN_PREVIEW, PP_GUARD_READINESS_TIME_ENTRY_ROW, PP_LOCK_PAY_GROUP_IMAGE_RUN, PP_LOCK_PAY_GROUP_IMAGE_SCHEDULE, PP_LOCK_PAYROLL_PREVIEW_RUN, drainScheduledEngagements, drainScheduledIncomplete, ppLockFirst } from './pp-read-tail-r67-native';
import { nativePpGuard, nativePpStatement, nativePpCommand, nativePpWriteOf } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import {activePayee} from './pp-read-tail-r53-native';
import { payrollItemSourceRows } from './payroll-item-source-read';
import { withPayrollPurchasedCommand, withPayrollPurchasedRead, withPayrollJobsPurchasedTransaction } from "@erpx/people-payroll-server/adapters/payroll-purchases";
import { peoplePackageEnforcementMode, type PackageEnforcementMode } from "@erpx/commercial-server/public/purchase-command-boundary";
import { packageClockSql, purchasedCapabilityPredicate } from "@erpx/commercial-server/public/purchased-capability-sql";
import type { CapabilityPurpose } from "@erpx/commercial-server/public/rules/packages";
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { isTransactionalSqlDatabase, type SqlDatabase, type SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {workContextGuards,financialConstraintError} from "@erpx/workflow-server/public/command-guards";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {prepareOwnerCommandStatements} from "@erpx/workflow-server/public/command-policies";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {createWorkflowCommandGuards,workflowActiveContext,workflowActiveGrant} from "@erpx/identity-access-server/public/workflow-command-authority";
import { thaiEvidenceForEmployee, thaiEvidenceGuards } from "@erpx/people-payroll-server/adapters/payroll-statutory";
import { payrollAdjustmentInputs, payrollAdjustmentSourceFresh, payrollAdjustmentGuards } from "@erpx/people-payroll-server/adapters/payroll-adjustments";
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { calculatePayrollItemForSystem } from '@erpx/people-payroll-server/public/people-payroll';
import { payrollBenefitSources } from '@erpx/benefits-server/public/payroll-source-facts';
import { systemPayrollPreviewEvents } from '@erpx/workflow-server/public/system-payroll-preview-events';
import { payrollScheduleSchema, payrollSubmitReviewSchema, type Schedule, type Run } from '@erpx/people-payroll-server/domain/payroll-readiness';
import { createPayrollReadinessApplication, type PayrollReadinessRepository, type PayrollReadinessPorts } from '@erpx/people-payroll-server/application/payroll-readiness';
export { payrollScheduleSchema, payrollSubmitReviewSchema, type PayrollBlocker } from '@erpx/people-payroll-server/domain/payroll-readiness';
type Permits = (companyId: string, purpose: CapabilityPurpose) => Promise<boolean>;
/**
 * Native submit-review commit. The single allow-listed write executes through
 * the mounted ledger-preserving people-payroll route; its envelope carries the
 * workflow fingerprint, operation, record, result and authority so replay
 * returns the exact application result. Every caller-unit guard stays on the
 * caller unit; no TS writer or fallback remains.
 */
async function nativeCommit<Result>(database: SqlDatabase,actor: WorkContext,key: string,operation: string,input: unknown,id: string,_version: number,result: Result,effects: SqlStatement[]): Promise<Result> {
    if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key)) throw new BusinessRuleError(422,'COMMAND_KEY_REQUIRED','Use a valid Idempotency-Key for this action.');
    const prior = await replayCommand<Result>(database,actor,key,operation,id,input);
    if (prior) return prior;
    const prepared = await prepareOwnerCommandStatements(database,actor,key,operation,input,id,_version,effects);
    const writeIndex = prepared.findIndex(effect => nativePpWriteOf(effect) !== null);
    if (writeIndex < 0 || prepared.filter(effect => nativePpWriteOf(effect) !== null).length !== 1)
        throw new ApiError(503,'NATIVE_PEOPLE_PAYROLL_WRITE_REQUIRED','One native payroll write is required for this command.');
    const write = nativePpWriteOf(prepared[writeIndex])!;
    const before = prepared.slice(0,writeIndex);
    const after = prepared.slice(writeIndex + 1);
    const requestHash = await sha256(JSON.stringify({
        actor: actor.userId, assignment: actor.assignmentId, role: actor.role, authority: actor.authority,
        company: actor.companyId, branch: actor.branchId, department: actor.departmentId,
        operation, recordId: id, input,
    }));
    const authority = { role: actor.role, assignmentId: actor.assignmentId, iam: actor.iam, ...actor.authority, companyId: actor.companyId, branchId: actor.branchId, departmentId: actor.departmentId };
    const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);
    try {
        await executeWithNativeEffects(database, [
            ...workContextGuards(database,actor,key),
            ...iamMutationGuards(database,actor,key),
            workflowAssignmentGuard(database,actor,key),
            ...before,
        ], {db:database,companyId:actor.companyId,key,now:Date.now()});
    } catch (error) { throw financialConstraintError(error) ?? error; }
    try {
        await nativePpCommand(actor,write.kind,write.values,key,Date.now(),{ operation,recordId: id,requestHash,result,authority });
    } catch (error) {
        if (['40001','40P01'].includes((error as {code?:unknown}).code as string)) throw error;
        try {
            if (actor.authority) {
                const active = await workflowActiveContext(database,actor);
                if (!active || active.revision !== actor.authority.revision || active.assignment_id !== actor.assignmentId || active.assignment_version !== actor.authority.assignmentVersion)
                    throw new BusinessRuleError(409,'WORK_CONTEXT_CHANGED','Your work role changed. Reload and review before submitting.');
                if (!await workflowActiveGrant(database,actor,Date.now()))
                    throw new BusinessRuleError(409,'WORK_ROLE_UNAVAILABLE','Your selected assignment is no longer valid. Choose a work role again.');
            }
            const committed = await replayCommand<Result>(database,actor,key,operation,id,input);
            if (committed) return committed;
        } catch (inspection) {
            if ((inspection as {code?:unknown}).code !== '25P02') throw inspection;
        }
        throw financialConstraintError(error) ?? error;
    }
    if (after.length) await database.batch(after);
    await clearWorkflowCommandAssertions(database,key).run();
    return result;
}

function context(provided?: SqlDatabase, mode: PackageEnforcementMode = "disabled", permits?: Permits, sourceChecks: (() => Promise<void>)[] = []): PayrollReadinessPorts<SqlStatement> {
    let database = provided!;
    const one = async <T>(kind: string, values: readonly unknown[]): Promise<T | null> =>
        (await nativePeoplePayrollReadAll<T>(kind, values, database)).results[0] ?? null;
    const repository: PayrollReadinessRepository<SqlStatement> = { readCostEvidenceBlockersEngagements(company_id: string, pay_group_id: string, currency: string, period_end: string, period_start: string, scope_engagement_id: string | null, scope_engagement_id2: string | null) {
            return nativePeoplePayrollReadAll<{ id: string; start_date: string; end_date: string | null; person_id: string; legal_name: string }>('people_payroll_rd_payroll_cost_evidence_engagements', [company_id, pay_group_id, currency, period_end, period_start, scope_engagement_id, scope_engagement_id2], database);
        },
        readCostEvidenceBlockersAssignments(id: string, company_id: string, period_end: string, period_start: string) {
            return nativePeoplePayrollReadAll<{ id: string; effective_from: string; effective_to: string | null; branch_id: string | null; department_id: string | null; evidence_status: string }>('people_payroll_rd_payroll_cost_evidence_assignments', [id, company_id, period_end, period_start], database);
        },
        readCostEvidenceBlockersTimeEntries(id: string, period_start: string, period_end: string) {
            return nativePeoplePayrollReadAll<{ work_date: string; cost_assignment_id: string | null; cost_branch_id: string | null; cost_department_id: string | null }>('people_payroll_rd_payroll_cost_evidence_time', [id, period_start, period_end], database);
        },
        readSourceBlockersRows(id: string) {
            return payrollItemSourceRows(database, id);
        },
        readSourceBlockersCurrent(company_id: string, pay_group_id: string, currency: string, period_end: string, period_start: string, scope_engagement_id: string | null, scope_engagement_id2: string | null) {
            return nativePeoplePayrollReadAll<{ id: string }>('people_payroll_rd_payroll_source_current', [company_id, pay_group_id, currency, period_end, period_start, scope_engagement_id, scope_engagement_id2], database);
        },
        readSourceBlockersGroup(pay_group_id: string, company_id: string) {
            return one<{ overtime_multiplier_bps: number; proration_method: string }>('people_payroll_rd_payroll_source_group', [pay_group_id, company_id]);
        },
        readSourceBlockersEngagement(engagementId: string, company_id: string) { return one('people_payroll_rd_payroll_source_engagement', [engagementId, company_id]); },
        readSourceBlockersPayee(value: string, company_id: string) { return activePayee<Record<string, unknown>>(database, value, company_id); },
        readSourceBlockersCompensation(engagementId: string, period_end: string, period_start: string) { return one('people_payroll_rd_payroll_source_compensation', [engagementId, period_end, period_start]); },
        readSourceBlockersEntries(engagementId: string, period_start: string, period_end: string) { return nativePeoplePayrollReadAll('people_payroll_rd_payroll_source_entries', [engagementId, period_start, period_end], database); },
        readSourceBlockersCostAssignments(engagementId: string, company_id: string, activeEnd: string, activeStart: string) { return nativePeoplePayrollReadAll('people_payroll_rd_payroll_source_cost_assignments', [engagementId, company_id, activeEnd, activeStart], database); },
        readSourceBlockersHandoffs(engagementId: string, period_start: string, period_end: string) { return nativePeoplePayrollReadAll('people_payroll_rd_payroll_source_handoffs', [engagementId, period_start, period_end], database); },
        readSourceBlockersBenefits(...args) { return payrollBenefitSources(database).readSourceBlockersBenefits(...args); },
        readSourceBlockersAdvances(company_id: string, engagementId: string, period_end: string, period_start: string, id: string) { return nativePeoplePayrollReadAll('people_payroll_rd_payroll_source_advances', [company_id, engagementId, period_end, period_start, id], database); },
        readAssertPayrollSourceFreshRun(runId: string) { return one<Run>('people_payroll_rd_payroll_source_fresh_run', [runId]); },
        readPayrollSourceGuardsRun(runId: string) {
            return one<{
                id: string;
                company_id: string;
                pay_group_id: string;
                country_pack_id: string | null;
                pay_date: string;
                mode: string;
                period_start: string;
                period_end: string;
                currency: string;
                scope_engagement_id: string | null;
                adjustment_of_run_id: string | null;
            }>('people_payroll_rd_payroll_source_guards_run', [runId]);
        },
        readPayrollSourceGuardsRows(runId: string) {
            return payrollItemSourceRows(database, runId);
        },
        guard18(key: string, value: "source-employee-count", company_id: string, pay_group_id: string, currency: string, period_end: string, period_start: string, scope_engagement_id: string | null, scope_engagement_id2: string | null, length: number) { return nativePpGuard("pp_guard_readiness_employee_count", key, value, [company_id, pay_group_id, currency, period_end, period_start, scope_engagement_id, scope_engagement_id2, length]); },
        guard19(key: string, value: string, pay_group_id: string, company_id: string, overtimeMultiplierBps: number, prorationMethod: string) { return nativePpGuard(PP_GUARD_READINESS_PAY_GROUP_VERSION, key, value, [pay_group_id, company_id, overtimeMultiplierBps, prorationMethod]); },
        guard20(key: string, value: string, engagement_id: string, company_id: string, pay_group_id: string, currency: string, version: number) { return nativePpGuard(PP_GUARD_READINESS_ENGAGEMENT_VERSION, key, value, [engagement_id, company_id, pay_group_id, currency, version]); },
        guard21(key: string, value: string, engagement_id: string, id: string, company_id: string, version: number, legal_name: string, preferred_name: string | null) { return nativePpGuard("pp_guard_readiness_people_row", key, value, [engagement_id, id, company_id, version, legal_name, preferred_name]); },
        guard22(key: string, value: string, id: string, engagement_id: string, version: number, period_end: string, period_start: string) { return nativePpGuard("pp_guard_readiness_wage_row", key, value, [id, engagement_id, version, period_end, period_start]); },
        guard23(key: string, value: string, engagement_id: string, period_start: string, period_end: string, length: number) { return nativePpGuard("pp_guard_readiness_time_count", key, value, [engagement_id, period_start, period_end, length]); },
        guard24(key: string, value: string, id: string, engagement_id: string, version: number, work_date: string, regular_hours: number, overtime_hours: number, cost_assignment_id: string | null, cost_branch_id: string | null, cost_department_id: string | null) { return nativePpGuard(PP_GUARD_READINESS_TIME_ENTRY_ROW, key, value, [id, engagement_id, version, work_date, regular_hours, overtime_hours, cost_assignment_id, cost_branch_id, cost_department_id]); },
        guard25(key: string, value: string, engagement_id: string, company_id: string, period_end: string, period_start: string, length: number) { return nativePpGuard("pp_guard_readiness_cost_count", key, value, [engagement_id, company_id, period_end, period_start, length]); },
        guard26(key: string, value: string, id: string, engagement_id: string, company_id: string, version: number, effective_from: string, effective_to: string | null, branch_id: string | null, department_id: string | null) { return nativePpGuard("pp_guard_readiness_cost_row", key, value, [id, engagement_id, company_id, version, effective_from, effective_to, branch_id, department_id]); },
        guard27(key: string, value: string, engagement_id: string, period_start: string, period_end: string, length: number) { return nativePpGuard("pp_guard_readiness_handoff_count", key, value, [engagement_id, period_start, period_end, length]); },
        guard28(key: string, value: string, id: string, engagement_id: string, request_version: number, minutes: number, work_date: string) { return nativePpGuard("pp_guard_readiness_handoff_row", key, value, [id, engagement_id, request_version, minutes, work_date]); },
        guard29(...args) { return payrollBenefitSources(database).guard29(...args); },
        guard30(...args) { return payrollBenefitSources(database).guard30(...args); },
        guard31(key: string, value: string, company_id: string, engagement_id: string, period_end: string, period_start: string, runId: string, length: number) { return nativePpGuard("pp_guard_readiness_advance_count", key, value, [company_id, engagement_id, period_end, period_start, runId, length]); },
        guard32(key: string, value: string, id: string, version: number) { return nativePpGuard(PP_GUARD_READINESS_ADVANCE_REPAYMENT, key, value, [id, version]); },
        readPayrollReadinessRun(runId: string, companyId: string) { return one<Run>('people_payroll_rd_payroll_readiness_run', [runId, companyId]); },
        readPayrollReadinessToday(pay_group_id: string, companyId: string) {
            return one<{ timezone: string }>('people_payroll_rd_payroll_readiness_today', [pay_group_id, companyId]);
        },
        readPayrollReadinessEmployees(companyId: string, pay_group_id: string, currency: string, period_end: string, period_start: string, scope_engagement_id: string | null, scope_engagement_id2: string | null) {
            return one<{ count: number }>('people_payroll_rd_payroll_readiness_employees', [companyId, pay_group_id, currency, period_end, period_start, scope_engagement_id, scope_engagement_id2]);
        },
        readPayrollReadinessContractors(companyId: string, pay_group_id: string, period_end: string, period_start: string) {
            return one<{ count: number }>('people_payroll_rd_payroll_readiness_contractors', [companyId, pay_group_id, period_end, period_start]);
        },
        readPayrollReadinessMissing(companyId: string, pay_group_id: string, currency: string, period_end: string, period_start: string, scope_engagement_id: string | null, scope_engagement_id2: string | null, currency2: string, period_start2: string, period_end2: string) {
            return nativePeoplePayrollReadAll<{ id: string; legal_name: string; person_id: string }>('people_payroll_rd_payroll_readiness_missing', [companyId, pay_group_id, currency, period_end, period_start, scope_engagement_id, scope_engagement_id2, currency2, period_start2, period_end2], database);
        },
        readPayrollReadinessMissingOvertimeRates(currency: string, period_start: string, period_end: string, companyId: string, pay_group_id: string, period_end2: string, period_start2: string, scope_engagement_id: string | null, scope_engagement_id2: string | null, period_start3: string, period_end3: string, period_start4: string, period_end4: string) {
            return nativePeoplePayrollReadAll<{ person_id: string; legal_name: string }>('people_payroll_rd_payroll_readiness_missing_overtime', [currency, period_start, period_end, companyId, pay_group_id, period_end2, period_start2, scope_engagement_id, scope_engagement_id2, period_start3, period_end3, period_start4, period_end4], database);
        },
        readPayrollReadinessPendingTime(companyId: string, pay_group_id: string, period_start: string, period_end: string) {
            return one<{ count: number }>('people_payroll_rd_payroll_readiness_pending_time', [companyId, pay_group_id, period_start, period_end]);
        },
        readSubmitPayrollReviewRun(runId: string, companyId: string) {
            return one<{ id: string; status: string; version: number; input_digest: string | null }>('people_payroll_rd_payroll_submit_review_run', [runId, companyId]);
        },
        guard41(key: string, value: "preview", runId: string, companyId: string, expectedVersion: number, inputDigest: string) { return nativePpGuard(PP_GUARD_READINESS_RUN_PREVIEW, key, value, [runId, companyId, expectedVersion, inputDigest]); },
        stageSubmitPayrollReviewEffect(userId: string, inputDigest: string, now: number, now2: number, runId: string, companyId: string, expectedVersion: number) { return nativePpStatement('pp_payroll_readiness_stmt_1').bind(userId, inputDigest, now, now2, runId, companyId, expectedVersion); },
        readGetPayrollScheduleGroup(groupId: string, companyId: string) { return one<Schedule>('people_payroll_rd_payroll_schedule_group', [groupId, companyId]); },
        readDrainPayrollSchedulesGroups() { return nativePeoplePayrollReadAll<Schedule>(mode==='enforced'?'people_payroll_rd_ready_groups_enforced':'people_payroll_rd_ready_groups_open',[],database); },
        readDrainPayrollSchedulesExisting(company_id: string, id: string, periodStart: string, periodEnd: string) { return one('people_payroll_rd_payroll_schedule_existing', [company_id, id, periodStart, periodEnd]); },
        async stageDrainPayrollSchedulesResult(id: string, company_id: string, id2: string, periodStart: string, periodEnd: string, payDate: string, currency: string, timestamp: number, timestamp2: number, company_id2: string, id3: string, periodStart2: string, periodEnd2: string, scheduleVersion: number) {
            const insert = (tx: SqlDatabase) => nativePpStatement('pp_payroll_readiness_stmt_3').bind(id, company_id, id2, periodStart, periodEnd, payDate, currency, timestamp, timestamp2, company_id2, id3, periodStart2, periodEnd2).run();
            if (mode === "disabled") return insert(database);
            let image: string | undefined;
            return fromNative(() => withPayrollJobsPurchasedTransaction(database, async (tx, permits) => {
                if (!await permits(company_id,"new-work")) return {success:true,meta:{changes:0}};
                const group = await ppLockFirst<{image:string}>(PP_LOCK_PAY_GROUP_IMAGE_SCHEDULE, [id2, company_id, scheduleVersion], tx, company_id);
                if (!group) return {success:true,meta:{changes:0}};
                image=group.image;
                return insert(tx);
            }, async tx => {
                if (image && image !== ((await nativePeoplePayrollReadAll<{ image: string }>('people_payroll_rd_pay_group_image', [id2, company_id], tx)).results[0]?.image ?? null)) throw new ApiError(409,"PAYROLL_SCHEDULE_CHANGED","The payroll schedule changed before its draft committed.");
            }));
        },
        readDrainPayrollScheduledPreviewsDue(value: number) {
            return nativePeoplePayrollReadAll<{
                id: string;
                timezone: string;
            }>(mode==='enforced'?'people_payroll_rd_ready_previews_enforced':'people_payroll_rd_ready_previews_open',[value],database);
        },
        async readDrainPayrollScheduledPreviewsRun(id: string) {
            const run = await ppLockFirst<{
                id: string;
                company_id: string;
                pay_group_id: string;
                period_start: string;
                period_end: string;
                pay_date: string;
                currency: string;
                status: string;
                version: number;
                revision: number;
                timezone: string;
                overtime_multiplier_bps: number;
                proration_method: "calendar_days" | "none";
            }>(PP_LOCK_PAYROLL_PREVIEW_RUN, [id], database);
            if (run && permits) {
                if (!await permits(run.company_id,"settle-existing")) return null;
                const image = await ppLockFirst<string>(PP_LOCK_PAY_GROUP_IMAGE_RUN, [run.pay_group_id, run.company_id, run.timezone, run.overtime_multiplier_bps, run.proration_method], database, run.company_id, "image");
                if (!image) return null;
                sourceChecks.push(async () => {
                    if (image !== ((await nativePeoplePayrollReadAll<{ image: string }>('people_payroll_rd_pay_group_image', [run.pay_group_id, run.company_id], database)).results[0]?.image ?? null)) throw new ApiError(409,"PAYROLL_SCHEDULE_CHANGED","The payroll schedule changed before its preview committed.");
                });
            }
            return run;
        },
        readDrainPayrollScheduledPreviewsPending(company_id: string, pay_group_id: string, period_start: string, period_end: string) {
            return payrollPendingTimeCount<{
                count: number;
            }>(database, company_id, pay_group_id, period_start, period_end).then(result => result.results[0] ?? null);
        },
        readDrainPayrollScheduledPreviewsContractors(company_id: string, pay_group_id: string, period_end: string, period_start: string) {
            return payrollContractorCount<{
                count: number;
            }>(database, company_id, pay_group_id, period_end, period_start).then(result => result.results[0] ?? null);
        },
        readDrainPayrollScheduledPreviewsEngagements(company_id: string, pay_group_id: string, currency: string, period_end: string, period_start: string) {
            return drainScheduledEngagements<{
                id: string;
                version: number;
                person_id: string;
                worker_type: string;
                employment_type: string;
                start_date: string;
                end_date: string | null;
                job_title: string;
                branch_id: string | null;
                department_id: string | null;
            }>(database, company_id, pay_group_id, currency, period_end, period_start);
        },
        readDrainPayrollScheduledPreviewsIncomplete(company_id: string, pay_group_id: string, currency: string, period_end: string, period_start: string, currency2: string, period_start2: string, period_end2: string) {
            return drainScheduledIncomplete(database, company_id, pay_group_id, currency, period_end, period_start, currency2, period_start2, period_end2);
        },
        stageDrainPayrollScheduledPreviewsCompleted(value: string, digest: string, timestamp: number, id: string) {
            return nativePpStatement('pp_payroll_readiness_stmt_4')
                .bind(value, digest, timestamp, id).run();
        },
        stageDrainPayrollScheduledPreviewsCompleted2(value: string, id: string, engagementId: string, workerType: string, value2: string, value3: string, gross: number, deductions: number, employer: number, net: number, currency: string, timestamp: number) {
            return nativePpStatement('pp_payroll_readiness_stmt_5')
                .bind(value, id, engagementId, workerType, value2, value3, gross, deductions, employer, net, currency, timestamp).run();
        },
        stageDrainPayrollScheduledPreviewsCompleted3(...args) { return systemPayrollPreviewEvents(database).stageDrainPayrollScheduledPreviewsCompleted3(...args); },
        stageDrainPayrollScheduledPreviewsCompleted4(...args) { return systemPayrollPreviewEvents(database).stageDrainPayrollScheduledPreviewsCompleted4(...args); },
        stageDrainPayrollScheduledPreviewsEffect(value: string, value2: number, id: string) {
            return nativePpStatement('pp_payroll_readiness_stmt_6').bind(value, value2, id).run();
        } };
    return { repository, clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, hash: sha256, authorize: requirePermission, prepare: async (holding) => { database = provided ?? (await holdingResources(holding)).write; }, commands: { replay: (...args) => replayCommand(database, ...args), commit: (...args) => nativeCommit(database, ...args) }, thaiEvidence: (...args) => fromNative(() => thaiEvidenceForEmployee(database, ...args)), thaiGuards: (...args) => thaiEvidenceGuards(database, ...args), adjustmentInputs: (run) => fromNative(() => payrollAdjustmentInputs(database, run)), adjustmentFresh: run => fromNative(() => payrollAdjustmentSourceFresh(database, run)), adjustmentGuards: (...args) => payrollAdjustmentGuards(database, ...args), calculate: (...args) => calculatePayrollItemForSystem(database, ...args), transactional: provided ? isTransactionalSqlDatabase(provided) : false, transaction: run => {
            if (!isTransactionalSqlDatabase(database))
                throw new Error('PAYROLL_TRANSACTION_REQUIRED');
            if (mode === "disabled") return database.transaction(tx => run(context(tx)));
            const checks: (() => Promise<void>)[] = [];
            return fromNative(() => withPayrollJobsPurchasedTransaction(database, (tx, permits) => run(context(tx, mode, permits, checks)), async () => {for (const check of checks) await check();}));
        }, deferred: (runId, code) => console.warn(JSON.stringify({ event: 'payroll_scheduled_preview_deferred', runId, code })) };
}
async function fromNative<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof ApiError)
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
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function assertPayrollSourceFresh(write: SqlDatabase, runId: string) { return invoke(() => createPayrollReadinessApplication(context(write)).assertPayrollSourceFresh(runId)); }
export async function payrollSourceGuards(write: SqlDatabase, key: string, runId: string) { return invoke(() => createPayrollReadinessApplication(context(write)).payrollSourceGuards(key, runId)); }
export async function payrollReadiness(actor: WorkContext, runId: string) { return withPayrollPurchasedRead(actor, tx => invoke(() => createPayrollReadinessApplication(context(tx)).payrollReadiness(actor, runId))); }
export async function submitPayrollReview(actor: WorkContext, runId: string, input: z.infer<typeof payrollSubmitReviewSchema>, key: string) { return withPayrollPurchasedCommand(actor, {key, operation:"people.payroll.submit-review", purpose:"settle-existing"}, tx => invoke(() => createPayrollReadinessApplication(context(tx)).submitPayrollReview(actor, runId, input, key))); }
export async function getPayrollSchedule(actor: WorkContext, groupId: string) { return withPayrollPurchasedRead(actor, tx => invoke(() => createPayrollReadinessApplication(context(tx)).getPayrollSchedule(actor, groupId))); }
export async function drainPayrollSchedules(write: SqlDatabase, now = new Date()) { const mode=await peoplePackageEnforcementMode();return invoke(() => createPayrollReadinessApplication(context(write,mode)).drainPayrollSchedules(now)); }
export async function drainPayrollScheduledPreviews(write: SqlDatabase, now = new Date()) { const mode=await peoplePackageEnforcementMode();return invoke(() => createPayrollReadinessApplication(context(write,mode)).drainPayrollScheduledPreviews(now)); }
