import {ppRd36SinglePred} from './pp-read-tail-r36-sources';
import { nativePpGuard, nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {activePayee} from './pp-read-tail-r53-native';
import { countryPacks, payrollPostingAccountMappings } from './pp-read-tail-r65-native';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import { nativePayGroupOptions } from './native-pay-group-options';
import {hireHandoffPayGroupSchema,type HireHandoffPayGroupResult} from '@erpx/people-payroll-server/domain/hire-handoff-pay-group';
import {withHireHandoffPayGroupCommand,hireHandoffPayGroupEnvelope} from '@erpx/people-payroll-server/adapters/hire-handoff-pay-group';
import {workforcePurchaseControls,withWorkforcePurchasedCommand} from "@erpx/people-payroll-server/adapters/workforce-purchases";
import {peoplePackageEnforcementMode} from '@erpx/commercial-server/public/development-package-enforcement';
import {withPeoplePurchasedRead,withPeoplePurchasedCommand,peopleOverviewPurchases} from "@erpx/people-payroll-server/adapters/people-purchases";
import { withPayrollPurchasedCommand, withPayrollPurchasedRead, withPayrollPaymentCommand, withPayrollPaymentRead } from "@erpx/people-payroll-server/adapters/payroll-purchases";
import {payrollDecisionNotificationEffects} from '@erpx/collaboration-server/public/native/native-payroll-decision-notification';
import { readListPage } from "@erpx/work-projection-server/public/list-page";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import {organizationGuard} from '@erpx/organization-server/public/organization-graph-guard';
import {validateStaffOrganization} from '@erpx/organization-server/public/organization';
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources, runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { calculateThaiHotelPayrollFixture, isThaiHotelPayrollMockEnabled, thaiHotelPayrollMockId } from "@erpx/platform-runtime-server/public/simulation-only-adapters";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativePpCommit} from '@erpx/people-payroll-server/adapters/native-people-payroll-commit';
import { directoryPerson, canReadCompensation, canManagePeople } from "@erpx/people-payroll-server/adapters/people-directory";
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import { type PayrollPostingItem } from "@erpx/people-payroll-server/adapters/payroll-accounting";
import { assertPayrollSourceFresh, payrollSourceGuards } from "@erpx/people-payroll-server/adapters/payroll-readiness";
import { prepareAttachmentBinding } from "@erpx/files-server/public/attachments/service";
import {snapshotMoney} from '@erpx/finance-server/public/company-money';
import { assertStatutoryRunReady, recognizedThaiPack, thaiEvidenceForEmployee, thaiEvidenceGuards, thaiPackForRun, type PayrollStatutoryRun } from "@erpx/people-payroll-server/adapters/payroll-statutory";
import { preparePayslipIssue } from "@erpx/people-payroll-server/adapters/payroll-payslips";
import { assertPayrollRecoveryDeductionLimits } from "@erpx/people-payroll-server/adapters/payroll-recoveries";
import { preparePayrollDeductionConsumption } from "@erpx/people-payroll-server/adapters/payroll-deductions";
import type { FileStore } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { createPersonSchema, createEngagementSchema, compensationSchema, compensationTransitionSchema, engagementTransitionSchema, payrollCostVerificationSchema, payGroupSchema, countryPackSchema, countryPackTransitionSchema, payrollRunSchema, paymentBatchSchema, timeEntrySchema, paymentConfirmationSchema, payrollPostSchema, payrollAccountMappingSchema, payrollCorrectionRequestSchema, payrollCorrectionDecisionSchema, finalPayPreparationSchema, payrollAdvanceRequestSchema, payrollAdvanceDecisionSchema, assignPayGroupSchema, timeEntryUpdateSchema, timeEntryReviewSchema } from '@erpx/people-payroll-server/domain/people-payroll';
import { createPeoplePayrollApplication, type PeoplePayrollRepository, type PeoplePayrollPorts } from '@erpx/people-payroll-server/application/people-payroll';
import { payrollWorkflowFacts } from '@erpx/workflow-server/public/payroll-owner-facts';
import { payrollOrganizationFacts } from '@erpx/organization-server/public/payroll-owner-facts';
import { payrollIdentityFacts } from '@erpx/identity-access-server/public/payroll-owner-facts';
import { payrollBenefitOwnerFacts } from '@erpx/benefits-server/public/payroll-owner-facts';
import { payrollFinanceFacts } from '@erpx/finance-server/public/payroll-owner-facts';
export { createPersonSchema, createEngagementSchema, compensationSchema, compensationTransitionSchema, engagementTransitionSchema, payrollCostVerificationSchema, payGroupSchema, countryPackSchema, countryPackTransitionSchema, payrollRunSchema, paymentBatchSchema, timeEntrySchema, paymentConfirmationSchema, payrollPostSchema, payrollAccountMappingSchema, payrollCorrectionRequestSchema, payrollCorrectionDecisionSchema, finalPayPreparationSchema, payrollAdvanceRequestSchema, payrollAdvanceDecisionSchema, assignPayGroupSchema, timeEntryUpdateSchema, timeEntryReviewSchema } from '@erpx/people-payroll-server/domain/people-payroll';
export { createPayrollAdjustment, editPayrollAdjustment, payrollAdjustmentCreateSchema, payrollAdjustmentEditSchema } from "@erpx/people-payroll-server/adapters/payroll-adjustments";
function context(provided?: SqlDatabase, actor?: WorkContext): PeoplePayrollPorts<SqlStatement> {
    let database = provided!, files: FileStore;
    const one = async <T>(kind: string, values: readonly unknown[]): Promise<T | null> =>
        (await nativePeoplePayrollReadAll<T>(kind, values, database)).results[0] ?? null;
    const repository: PeoplePayrollRepository<SqlStatement> = { readPayrollCostAssignmentsEngagement(engagementId: string, companyId: string) { return one('people_payroll_rd_payroll_cost_engagement', [engagementId, companyId]); },
        readPayrollCostAssignmentsEffect(engagementId: string, companyId: string) {
            return nativePeoplePayrollReadAll('people_payroll_rd_payroll_cost_assignments', [engagementId, companyId], database);
        },
        readVerifyPayrollCostAssignmentAssignment(assignmentId: string, companyId: string) {
            return one<{ id: string; engagement_id: string; effective_from: string; effective_to: string | null; branch_id: string | null; department_id: string | null; evidence_status: string; source: string; version: number; start_date: string; current_branch_id: string | null; current_department_id: string | null }>('people_payroll_rd_payroll_cost_assignment_detail', [assignmentId, companyId]);
        },
        readVerifyPayrollCostAssignmentHistory(engagement_id: string, companyId: string) { return one('people_payroll_rd_payroll_cost_history', [engagement_id, companyId]); },
        guard5(commandId: string, value: "assignment-version", assignmentId: string, companyId: string, expectedVersion: number) { return nativePpGuard("pp_guard_cost_assignment_version", commandId, value, [assignmentId, companyId, expectedVersion]); },
        stageVerifyPayrollCostAssignmentEffect(now: number, assignmentId: string, companyId: string, expectedVersion: number) { return nativePpStatement('people_payroll_stmt_1').bind(now, assignmentId, companyId, expectedVersion); },
        stageVerifyPayrollCostAssignmentEffect2(value: string, companyId: string, assignmentId: string, userId: string, evidenceRef: string, expectedVersion: number, now: number) { return nativePpStatement('people_payroll_stmt_2').bind(value, companyId, assignmentId, userId, evidenceRef, expectedVersion, now); },
        stageVerifyPayrollCostAssignmentEffect3(assignmentId: string) { return nativePpStatement('people_payroll_stmt_46').bind(assignmentId); },
        stageVerifyPayrollCostAssignmentEffect4(now: number, assignmentId: string, companyId: string) {
            return nativePpStatement('people_payroll_stmt_3').bind(now, assignmentId, companyId);
        },
        readCommandCurrent(...args) { return payrollWorkflowFacts(database).readCommandCurrent(...args); },
        readCommandOld(id: string) { return one('people_payroll_rd_payroll_command_receipt', [id]); },
        stageReceiptEffect(id: string, operation: string, digest: string, value: string, now: number) {
            return nativePpStatement('people_payroll_stmt_4')
                .bind(id, operation, digest, value, now);
        },
        readListPeopleRows(...args) { return payrollOrganizationFacts(database).readListPeopleRows(...args); },
        readGetPersonCompensation(engagement_id: string | number | null) { return one('people_payroll_rd_payroll_person_compensation', [engagement_id]); },
        async readGetPersonLeavetime(personId: string, companyId: string, branchId: string | null, branchId2: string | null) { return nativePeoplePayrollReadAll(await peoplePackageEnforcementMode()==='enforced'?'people_payroll_rd_person_leave_enforced':'people_payroll_rd_person_leave_open',[personId,companyId,branchId,branchId2],database); },
        async readGetPersonLeavetime2(engagement_id: string | number | null) { return nativePeoplePayrollReadAll(await peoplePackageEnforcementMode()==='enforced'?'people_payroll_rd_person_time_enforced':'people_payroll_rd_person_time_open',[engagement_id],database); },
        readGetPersonRevisions(engagement_id: string | number | null) { return nativePeoplePayrollReadAll('people_payroll_rd_payroll_person_revisions', [engagement_id], database); },
        readGetPersonRecommendedPay(companyId: string, position_id: string | number) {
            return one<{ currency: string; monthly_amount_minor: number; version: number }>('people_payroll_rd_payroll_recommended_pay', [companyId, position_id]);
        },
        readGetPersonRecommendedLeave(companyId: string, level_id: string | number) {
            return one<{ name: string; version: number; annual_days: number; sick_days: number }>('people_payroll_rd_payroll_recommended_leave', [companyId, level_id]);
        },
        readGetPersonLeaveAssignment(companyId: string, engagement_id: string | number) {
            return one<{ name: string; version: number; effective_from: string; effective_to: string | null }>('people_payroll_rd_payroll_leave_assignment', [companyId, engagement_id]);
        },
        readPeopleSummaryPeopleactivecontractorsrunspending(actor: WorkContext) {
            return one<{ count: number }>('people_payroll_rd_payroll_summary_people', scopeRead(actor));
        },
        readPeopleSummaryPeopleactivecontractorsrunspending2(actor: WorkContext) {
            return one<{ count: number }>('people_payroll_rd_payroll_summary_active', scopeRead(actor));
        },
        readPeopleSummaryPeopleactivecontractorsrunspending3(actor: WorkContext) {
            return one<{ count: number }>('people_payroll_rd_payroll_summary_contractor', scopeRead(actor));
        },
        readPeopleSummaryPeopleactivecontractorsrunspending4(companyId: string) {
            return one<{ count: number }>('people_payroll_rd_payroll_runs_open_count', [companyId]);
        },
        readPeopleSummaryPeopleactivecontractorsrunspending5(actor: WorkContext, value: 0 | 1, userId: string) {
            return one<{ count: number }>('people_payroll_rd_payroll_summary_pending_leave', [...scopeRead(actor), value, userId]);
        },
        stageCreatePersonEffect(personId: string, value: null, companyId: string, legalName: string, value2: string | null, value3: string | null, value4: string | null, countryCode: string, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_5').bind(personId, value, companyId, legalName, value2, value3, value4, countryCode, userId, now, now2); },
        readCreateEngagementPerson(personId: string, companyId: string) { return one('people_payroll_rd_payroll_person_engagement', [personId, companyId]); },
        stageCreateEngagementEffect(engagementId: string, personId: string, companyId: string, value: string | null, value2: string | null, workerType: "employee" | "contractor", employmentType: "contractor" | "salaried" | "daily" | "hourly" | "shift", value3: "onboarding", startDate: string, value4: string | null, value5: string | null, jobTitle: string, currency: string, value6: string | null, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_6').bind(engagementId, personId, companyId, value, value2, workerType, employmentType, value3, startDate, value4, value5, jobTitle, currency, value6, userId, now, now2); },
        readCreateCompensationE(engagementId: string, companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) { return one<Record<string, string | number | null>>('people_payroll_rd_payroll_engagement_scoped', [engagementId, companyId, branchId, branchId2, departmentId, departmentId2]); },
        guard31(key: string, value: "engagement", engagementId: string, version: string | number | null, currency: string) { return nativePpGuard("pp_guard_engagement_version_currency", key, value, [engagementId, version, currency]); },
        stageCreateCompensationEffect(id: string, engagementId: string, effectiveFrom: string, value: string | null, payFrequency: "weekly" | "fortnightly" | "semimonthly" | "monthly" | "off_cycle", base: number, hourly: number, daily: number, standardDailyHours: number, expectedHours: number, currency: string, value2: string, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_7').bind(id, engagementId, effectiveFrom, value, payFrequency, base, hourly, daily, standardDailyHours, expectedHours, currency, value2, userId, now, now2); },
        async readPayrollOptionsEffect(companyId: string) { return nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_payroll_options_groups', [companyId], database); },
        readAssignPayGroupMissing(...args) { return payrollOrganizationFacts(database).readAssignPayGroupMissing(...args); },
        guard35(key: string, value: "engagement", engagementId: string, companyId: string, expectedVersion: number, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) { return nativePpGuard("pp_guard_engagement_version_scoped", key, value, [engagementId, companyId, expectedVersion, branchId, branchId2, departmentId, departmentId2]); },
        guard36(...args) { return payrollOrganizationFacts(database).guard36(...args); },
        guard37(key: string, value: "pay-group", payGroupId: string | null, engagementId: string, payGroupId2: string | null) { return nativePpGuard("pp_guard_pay_group_null_or_active", key, value, [payGroupId, engagementId, payGroupId2]); },
        stageAssignPayGroupEffect(payGroupId: string | null, now: number, engagementId: string) { return nativePpStatement('people_payroll_stmt_8').bind(payGroupId, now, engagementId); },
        readTransitionCompensationEffect(compensationId: string, companyId: string) { return one('people_payroll_rd_payroll_compensation_draft', [compensationId, companyId]); },
        readTransitionCompensationRow(compensationId: string, companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) { return one<Record<string, string | number | null>>('people_payroll_rd_payroll_compensation_scoped', [compensationId, companyId, branchId, branchId2, departmentId, departmentId2]); },
        guard41(key: string, value: "revision", compensationId: string, expectedVersion: number, value2: "approved" | "draft") { return nativePpGuard("pp_guard_compensation_revision_version", key, value, [compensationId, expectedVersion, value2]); },
        guard42(key: string, value: "overlap", engagement_id: string | number | null, compensationId: string, effective_to: string | number | null, effective_from: string | number | null) { return nativePpGuard("pp_guard_compensation_overlap", key, value, [engagement_id, compensationId, effective_to, effective_from]); },
        stageTransitionCompensationEffect(status: "approved" | "superseded", userId: string, now: number, compensationId: string) { return nativePpStatement('people_payroll_stmt_9').bind(status, userId, now, compensationId); },
        stageTransitionCompensationEffect2(...args) { return payrollWorkflowFacts(database).stageTransitionCompensationEffect2(...args); },
        readTransitionEngagementRow(engagementId: string, companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) {
            return one<{ id: string; person_id: string; user_id: string | null; status: string; version: number; start_date: string; end_date: string | null; branch_id: string | null; department_id: string | null; position_id: string | null; level_id: string | null; manager_person_id: string | null }>('people_payroll_rd_payroll_engagement_user_scoped', [engagementId, companyId, branchId, branchId2, departmentId, departmentId2]);
        },
        guard46(key: string, value: "engagement", engagementId: string, companyId: string, expectedVersion: number, status: string) { return nativePpGuard("pp_guard_engagement_version", key, value, [engagementId, companyId, expectedVersion, status]); },
        guard47(...args) { return payrollOrganizationFacts(database).guard47(...args); },
        stageTransitionEngagementEffect(status: "active" | "suspended" | "ended", status2: "active" | "suspended" | "ended", value: string | null, now: number, engagementId: string) { return nativePpStatement('people_payroll_stmt_10').bind(status, status2, value, now, engagementId); },
        stageTransitionEngagementEffect2(person_id: string, person_id2: string) { return nativePpStatement('people_payroll_stmt_11').bind(person_id, person_id2); },
        stageTransitionEngagementEffect3(...args) { return payrollIdentityFacts(database).stageTransitionEngagementEffect3(...args); },
        readCreateTimeEntryE(engagementId: string, companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) { return one<Record<string, string | number | null>>('people_payroll_rd_payroll_active_engagement_user_scoped', [engagementId, companyId, branchId, branchId2, departmentId, departmentId2]); },
        guard52(key: string, value: "engagement", engagementId: string, version: string | number | null) { return nativePpGuard("pp_guard_active_engagement", key, value, [engagementId, version]); },
        stageCreateTimeEntryEffect(id: string, engagementId: string, companyId: string, workDate: string, regularHours: number, overtimeHours: number, note: string, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_12').bind(id, engagementId, companyId, workDate, regularHours, overtimeHours, note, userId, now, now2); },
        readUpdateTimeEntryEntry(entryId: string, companyId: string, userId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) { return one<Record<string, string | number | null>>('people_payroll_rd_payroll_time_entry_scoped', [entryId, companyId, userId, branchId, branchId2, departmentId, departmentId2]); },
        guard55(key: string, value: "editable-time", entryId: string, expectedVersion: number, userId: string) { return nativePpGuard("pp_guard_editable_time_entry", key, value, [entryId, expectedVersion, userId]); },
        stageUpdateTimeEntryEffect(workDate: string, regularHours: number, overtimeHours: number, note: string, now: number, entryId: string) { return nativePpStatement('people_payroll_stmt_13').bind(workDate, regularHours, overtimeHours, note, now, entryId); },
        guard57(key: string, value: "reviewable-time", entryId: string, companyId: string, expectedVersion: number, userId: string, userId2: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) { return nativePpGuard("pp_guard_reviewable_time_entry", key, value, [entryId, companyId, expectedVersion, userId, userId2, branchId, branchId2, departmentId, departmentId2]); },
        stageRejectTimeEntryEffect(reason: string, now: number, entryId: string) { return nativePpStatement('people_payroll_stmt_14').bind(reason, now, entryId); },
        stageRejectTimeEntryEffect2(...args) { return payrollWorkflowFacts(database).stageRejectTimeEntryEffect2(...args); },
        guard60(key: string, value: "time", entryId: string, companyId: string, expectedVersion: number, userId: string, userId2: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) { return nativePpGuard("pp_guard_reviewable_time_entry", key, value, [entryId, companyId, expectedVersion, userId, userId2, branchId, branchId2, departmentId, departmentId2]); },
        stageApproveTimeEntryEffect(userId: string, now: number, entryId: string) { return nativePpStatement('people_payroll_stmt_15').bind(userId, now, entryId); },
        stageApproveTimeEntryEffect2(...args) { return payrollWorkflowFacts(database).stageApproveTimeEntryEffect2(...args); },
        stageCreatePayGroupEffect(groupId: string, companyId: string, name: string, countryCode: string, currency: string, frequency: "weekly" | "fortnightly" | "semimonthly" | "monthly", timezone: string, overtimeMultiplierBps: number, prorationMethod: "calendar_days" | "none", userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_16').bind(groupId, companyId, name, countryCode, currency, frequency, timezone, overtimeMultiplierBps, prorationMethod, userId, now, now2); },
        stageCreateCountryPackEffect(packId: string, countryCode: string, version: string, value: "testing", value2: string, value3: string, userId: string, now: number, now2: number, value4: string | null, value5: string | null, value6: string | null, value7: string | null) { return nativePpStatement('people_payroll_stmt_17').bind(packId, countryCode, version, value, value2, value3, userId, now, now2, value4, value5, value6, value7); },
        readListCountryPacksEffect() { return countryPacks(database); },
        readTransitionCountryPackPack(packId: string) {
            return one<{
                status: string;
                country_code: string;
                version: string;
                rules_json: string;
                created_by: string;
                record_version: number;
                source_digest: string | null;
                adapter_id: string | null;
            }>('people_payroll_rd_payroll_country_pack', [packId]);
        },
        guard67(commandId: string, value: "pack-status", packId: string, status: string, record_version: number, source_digest: string) { return nativePpGuard("pp_guard_country_pack_status", commandId, value, [packId, status, record_version, source_digest]); },
        stageTransitionCountryPackEffect(status: "superseded" | "active" | "validated", proof: string, userId: string, now: number, packId: string) { return nativePpStatement('people_payroll_stmt_18').bind(status, proof, userId, now, packId); },
        stageTransitionCountryPackEffect2(...args) { return payrollWorkflowFacts(database).stageTransitionCountryPackEffect2(...args); },
        readCalculateItemPayee(person_id: string, company_id: string) {
            return activePayee<{
                id: string;
                version: number;
                legal_name: string;
                preferred_name: string | null;
            }>(database, person_id, company_id);
        },
        readCalculateItemCompensation(id: string, period_end: string, period_start: string) { return one<Record<string, string | number | null>>('people_payroll_rd_payroll_calc_compensation', [id, period_end, period_start]); },
        readCalculateItemTime(id: string, period_start: string, period_end: string) {
            return nativePeoplePayrollReadAll<{ id: string; version: number; work_date: string; regular_hours: number; overtime_hours: number; cost_assignment_id: string | null; cost_branch_id: string | null; cost_department_id: string | null }>('people_payroll_rd_payroll_calc_time', [id, period_start, period_end], database);
        },
        readCalculateItemHandoffs(id: string, period_start: string, period_end: string) {
            return nativePeoplePayrollReadAll<{ id: string; request_id: string; request_version: number; minutes: number; work_date: string }>('people_payroll_rd_payroll_calc_handoffs', [id, period_start, period_end], database);
        },
        readCalculateItemBenefitInputs(...args) { return payrollBenefitOwnerFacts(database).readCalculateItemBenefitInputs(...args); },
        readCalculateItemAdvanceRepayments(company_id: string, id: string, period_end: string, period_start: string, id2: string) {
            return nativePeoplePayrollReadAll<{ id: string; version: number; amount_minor: number; due_period_start: string; due_period_end: string; reason: string }>('people_payroll_rd_payroll_calc_advance_repayments', [company_id, id, period_end, period_start, id2], database);
        },
        readCalculateItemCostAssignments(id: string, company_id: string, activeEnd: string, activeStart: string) {
            return nativePeoplePayrollReadAll<{ id: string; effective_from: string; effective_to: string | null; branch_id: string | null; department_id: string | null; evidence_status: string; version: number }>('people_payroll_rd_payroll_calc_cost_assignments', [id, company_id, activeEnd, activeStart], database);
        },
        guard77(key: string, value: "pay-group", payGroupId: string, companyId: string, currency: string) { return nativePpGuard("pp_guard_pay_group_currency", key, value, [payGroupId, companyId, currency]); },
        guard78(key: string, value: "duplicate-period", companyId: string, payGroupId: string, periodEnd: string, periodStart: string) { return nativePpGuard("pp_guard_payroll_run_duplicate_period", key, value, [companyId, payGroupId, periodEnd, periodStart]); },
        guard79(key: string, value: "statutory-pack", id: string, record_version: number, sourceDigest: string) { return nativePpGuard("pp_guard_country_pack_active", key, value, [id, record_version, sourceDigest]); },        readPrepareFinalPayTask(taskId: string, companyId: string) {
            return one<{ id: string; version: number; status: string; assignee_id: string | null; clearance_type: string | null; case_id: string; person_id: string; definition: string; engagement_id: string; pay_group_id: string | null; currency: string; end_date: string | null }>('people_payroll_rd_payroll_final_pay_task', [taskId, companyId]);
        },
        guard82(key: string, value: "task-version", taskId: string, companyId: string, expectedTaskVersion: number, userId: string) { return nativePpGuard("pp_guard_prep_task_version", key, value, [taskId, companyId, expectedTaskVersion, userId]); },
        guard83(key: string, value: "engagement-pay-group", engagement_id: string, companyId: string, payGroupId: string, currency: string) { return nativePpGuard("pp_guard_engagement_pay_group", key, value, [engagement_id, companyId, payGroupId, currency]); },
        guard84(key: string, value: "one-final-pay", taskId: string) { return nativePpGuard("pp_guard_final_pay_unique", key, value, [taskId]); },
        guard85(key: string, value: "statutory-pack", id: string, record_version: number, sourceDigest: string) { return nativePpGuard("pp_guard_country_pack_active", key, value, [id, record_version, sourceDigest]); },
        stagePrepareFinalPayEffect(runId: string, companyId: string, payGroupId: string, value: string | null, engagement_id: string, periodStart: string, periodEnd: string, payDate: string, currency: string, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_19').bind(runId, companyId, payGroupId, value, engagement_id, periodStart, periodEnd, payDate, currency, userId, now, now2); },
        stagePrepareFinalPayEffect2(prepId: string, companyId: string, taskId: string, case_id: string, engagement_id: string, runId: string, reason: string, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_20').bind(prepId, companyId, taskId, case_id, engagement_id, runId, reason, userId, now, now2); },
        stagePrepareFinalPayEffect3(value: string, prepId: string, taskId: string, runId: string, companyId: string, userId: string, expectedTaskVersion: number, value2: string, now: number) { return nativePpStatement('people_payroll_stmt_21').bind(value, prepId, taskId, runId, companyId, userId, expectedTaskVersion, value2, now); },
        readRequestPayrollAdvanceEngagement(engagementId: string, companyId: string) {
            return one<{ id: string; company_id: string; currency: string; status: string; pay_group_id: string | null; person_id: string; user_id: string; legal_name: string }>('people_payroll_rd_payroll_advance_request_engagement', [engagementId, companyId]);
        },
        guard90(key: string, value: "engagement", engagementId: string, companyId: string, currency: string) { return nativePpGuard("pp_guard_advance_engagement", key, value, [engagementId, companyId, currency]); },
        guard91(key: string, value: "no-pending-advance", engagementId: string) { return nativePpGuard("pp_guard_advance_no_pending", key, value, [engagementId]); },
        stageRequestPayrollAdvanceEffect(id: string, companyId: string, id2: string, person_id: string, amountMinor: number, installmentCount: number, firstDeductionPeriod: string, currency: string, reason: string, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_22').bind(id, companyId, id2, person_id, amountMinor, installmentCount, firstDeductionPeriod, currency, reason, userId, now, now2); },
        stageRequestPayrollAdvanceEffect2(value: string, id: string, companyId: string, userId: string, value2: 1, value3: string, now: number) { return nativePpStatement('people_payroll_stmt_23').bind(value, id, companyId, userId, value2, value3, now); },
        stageRequestPayrollAdvanceEffect3(...args) { return payrollIdentityFacts(database, actor).stageRequestPayrollAdvanceEffect3(...args); },
        readDecidePayrollAdvanceRow(advanceId: string, companyId: string) { return one<Record<string, string | number | null>>('people_payroll_rd_payroll_advance_row', [advanceId, companyId]); },
        guard96(key: string, value: "advance-version", advanceId: string, companyId: string, expectedVersion: number) { return nativePpGuard("pp_guard_advance_version", key, value, [advanceId, companyId, expectedVersion]); },
        stageDecidePayrollAdvanceStatements(status: "approved" | "rejected" | "cancelled", status2: "approved" | "rejected" | "cancelled", userId: string, reason: string, now: number, now2: number, advanceId: string) { return nativePpStatement('people_payroll_stmt_24').bind(status, status2, userId, reason, now, now2, advanceId); },
        stageDecidePayrollAdvanceStatements2(value: string, advanceId: string, companyId: string, value2: "approved" | "rejected" | "cancelled", userId: string, version: number, value3: string, now: number) { return nativePpStatement('people_payroll_stmt_25').bind(value, advanceId, companyId, value2, userId, version, value3, now); },
        ...payrollDecisionNotificationEffects(()=>database, actor!),
        stageDecidePayrollAdvanceEffect(value: string, advanceId: string, companyId: string, value2: number, value3: string, value4: string, value5: number, now: number) { return nativePpStatement('people_payroll_stmt_26').bind(value, advanceId, companyId, value2, value3, value4, value5, now); },
        readPayrollAdvancePageRows(value: string[], privileged: boolean) { return nativePeoplePayrollReadAll<Record<string, unknown>>(privileged ? 'people_payroll_rd_payroll_advance_page_rows_priv' : 'people_payroll_rd_payroll_advance_page_rows_own', value, database); },
        readPayrollAdvancePageOptions(value: string[], privileged: boolean) { return nativePeoplePayrollReadAll<Record<string, unknown>>(privileged ? 'people_payroll_rd_payroll_advance_options_priv' : 'people_payroll_rd_payroll_advance_options_own', value, database); },
        readPayrollAdvanceAlertTargetEffect(...args) { return payrollIdentityFacts(database).readPayrollAdvanceAlertTargetEffect(...args); },
        readPayrollPostingOptionsChartsperiodsmappingsgroups(...args) { return payrollFinanceFacts(database).readPayrollPostingOptionsChartsperiodsmappingsgroups(...args); },
        readPayrollPostingOptionsChartsperiodsmappingsgroups2(...args) { return payrollFinanceFacts(database).readPayrollPostingOptionsChartsperiodsmappingsgroups2(...args); },
        readPayrollPostingOptionsChartsperiodsmappingsgroups3(companyId: string) { return payrollPostingAccountMappings(database, companyId); },
        async readPayrollPostingOptionsChartsperiodsmappingsgroups4(companyId: string) { return nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_payroll_options_groups', [companyId], database); },
        readPayrollPostingOptionsAccounts(...args) { return payrollFinanceFacts(database).readPayrollPostingOptionsAccounts(...args); },
        readResolvePayrollPostRun(runId: string, companyId: string) {
            return one<{ pay_group_id: string; period_end: string }>('people_payroll_rd_payroll_post_run', [runId, companyId]);
        },
        readResolvePayrollPostMapping(value: string[], input: {
            expectedVersion: number;
            chartId?: string | undefined;
            periodId?: string | undefined;
            entryDate?: string | undefined;
            accountMappingId?: string | undefined;
            expenseAccountId?: string | undefined;
            netPayableAccountId?: string | undefined;
            taxPayableAccountId?: string | undefined;
            employerContributionAccountId?: string | undefined;
            employerExpenseAccountId?: string | undefined;
            socialSecurityPayableAccountId?: string | undefined;
            advanceReceivableAccountId?: string | undefined;
            benefitPayableAccountId?: string | undefined;
            otherDeductionPayableAccountId?: string | undefined;
            serviceChargeExpenseAccountId?: string | undefined;
            overtimeExpenseAccountId?: string | undefined;
            bonusExpenseAccountId?: string | undefined;
        }) {
            const kind = input.accountMappingId ? 'people_payroll_rd_payroll_account_mapping_approved_id' : 'people_payroll_rd_payroll_account_mapping_approved';
            return one<{ id: string; chart_id: string; accounts_json: string; version: number }>(kind, value);
        },
        readResolvePayrollPostPeriods(...args) { return payrollFinanceFacts(database).readResolvePayrollPostPeriods(...args); },
        readResolvePayrollPostNext(...args) { return payrollFinanceFacts(database).readResolvePayrollPostNext(...args); },
        readResolvePayrollPostEffect(...args) { return payrollFinanceFacts(database).readResolvePayrollPostEffect(...args); },
        readSavePayrollAccountMappingGroup(payGroupId: string, companyId: string) {
            return one<{ id: string; currency: string }>('people_payroll_rd_payroll_active_pay_group', [payGroupId, companyId]);
        },
        readSavePayrollAccountMappingChart(...args) { return payrollFinanceFacts(database).readSavePayrollAccountMappingChart(...args); },
        readSavePayrollAccountMappingAccounts(...args) { return payrollFinanceFacts(database).readSavePayrollAccountMappingAccounts(...args); },
        stageSavePayrollAccountMappingEffect(id: string, companyId: string, payGroupId: string, chartId: string, value: string, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_27').bind(id, companyId, payGroupId, chartId, value, userId, now, now2); },
        readApprovePayrollAccountMappingRow(mappingId: string, companyId: string) {
            return one<{ id: string; pay_group_id: string; created_by: string; status: string; version: number }>('people_payroll_rd_payroll_account_mapping_row', [mappingId, companyId]);
        },
        guard141(...args) { return payrollIdentityFacts(database, actor).guard141(...args); },
        stageApprovePayrollAccountMappingEffect(now: number, companyId: string, pay_group_id: string) { return nativePpStatement('people_payroll_stmt_28').bind(now, companyId, pay_group_id); },
        stageApprovePayrollAccountMappingEffect2(userId: string, now: number, mappingId: string) { return nativePpStatement('people_payroll_stmt_29').bind(userId, now, mappingId); },
        readPreparePayrollAccrualRun(runId: string, companyId: string) {
            return one<Record<string, string | number | null>>('people_payroll_rd_payroll_accrual_run', [runId, companyId]);
        },
        readPreparePayrollAccrualItems(runId: string) {
            return nativePeoplePayrollReadAll<PayrollPostingItem & { worker_type: string }>('people_payroll_rd_payroll_accrual_items', [runId], database);
        },
        readPreparePayrollAccrualValid(...args) { return payrollFinanceFacts(database).readPreparePayrollAccrualValid(...args); },
        guard147(key: string, value: "payroll-run", runId: string, companyId: string, expectedVersion: number) { return nativePpGuard("pp_guard_run_evidence_approved", key, value, [runId, companyId, expectedVersion]); },
        guard148(key: string, value: "payroll-mapping", resolvedMappingId: string, companyId: string, runId: string, resolvedMappingVersion: number | null) { return nativePpGuard("pp_guard_run_mapping", key, value, [resolvedMappingId, companyId, runId, resolvedMappingVersion]); },
        guard149(key: string, value: "payroll-items", runId: string) { return nativePpGuard("pp_guard_run_items_settled", key, value, [runId]); },
        guard150(key: string, value: "payroll-posting-unique", runId: string) { return nativePpGuard("pp_guard_posting_unique", key, value, [runId]); },
        readRequestPayrollCorrectionRun(runId: string, companyId: string) {
            return one<{ id: string; status: string; version: number; revision: number; input_digest: string | null; totals_json: string }>('people_payroll_rd_payroll_correction_run', [runId, companyId]);
        },
        guard159(key: string, value: "approved-run", runId: string, companyId: string, expectedVersion: number, revision: number, input_digest: string) { return nativePpGuard("pp_guard_approved_run_evidence", key, value, [runId, companyId, expectedVersion, revision, input_digest]); },
        stageRequestPayrollCorrectionEffect(id: string, runId: string, companyId: string, version: number, revision: number, input_digest: string, totals_json: string, reason: string, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_31').bind(id, runId, companyId, version, revision, input_digest, totals_json, reason, userId, now, now2); },
        stageRequestPayrollCorrectionEffect2(value: string, id: string, runId: string, companyId: string, userId: string, version: number, value2: string, now: number) { return nativePpStatement('people_payroll_stmt_32').bind(value, id, runId, companyId, userId, version, value2, now); },
        stageRequestPayrollCorrectionEffect3(...args) { return payrollIdentityFacts(database, actor).stageRequestPayrollCorrectionEffect3(...args); },
        readDecidePayrollCorrectionRow(correctionId: string, companyId: string) { return one<Record<string, string | number | null>>('people_payroll_rd_payroll_correction_detail', [correctionId, companyId]); },
        guard164(key: string, value: "correction-version", correctionId: string, companyId: string, expectedVersion: number) { return nativePpGuard("pp_guard_correction_version", key, value, [correctionId, companyId, expectedVersion]); },
        guard165(key: string, value: "run-evidence", run_id: string | number | null, companyId: string, run_version: string | number | null, run_revision: string | number | null, input_digest: string | number | null) { return nativePpGuard("pp_guard_approved_run_evidence", key, value, [run_id, companyId, run_version, run_revision, input_digest]); },
        stageDecidePayrollCorrectionStatements(status: "approved" | "rejected" | "cancelled", userId: string, reason: string, now: number, now2: number, correctionId: string) { return nativePpStatement('people_payroll_stmt_33').bind(status, userId, reason, now, now2, correctionId); },
        stageDecidePayrollCorrectionStatements2(value: string, correctionId: string, run_id: string | number | null, companyId: string, status: "approved" | "rejected" | "cancelled", userId: string, run_version: string | number | null, value2: string, now: number) { return nativePpStatement('people_payroll_stmt_34').bind(value, correctionId, run_id, companyId, status, userId, run_version, value2, now); },

        stageDecidePayrollCorrectionEffect(value: string, now: number, run_id: string | number | null) { return nativePpStatement('people_payroll_stmt_35').bind(value, now, run_id); },
        readPayrollCorrectionAlertTargetEffect(...args) { return payrollIdentityFacts(database).readPayrollCorrectionAlertTargetEffect(...args); },
        readExportPayrollReviewRun(runId: string, companyId: string) {
            return one<{ id: string; status: string; revision: number; input_digest: string | null; currency: string; period_start: string; period_end: string }>('people_payroll_rd_payroll_export_run', [runId, companyId]);
        },
        readExportPayrollReviewExisting(runId: string, revision: number) {
            return one<{ checksum_sha256: string }>('people_payroll_rd_payroll_export_existing', [runId, revision]);
        },
        readExportPayrollReviewItems(runId: string) {
            return nativePeoplePayrollReadAll<{ legal_name: string; worker_type: string; gross_minor: number; deductions_minor: number; employer_cost_minor: number; net_minor: number; currency: string; input_snapshot_json: string }>('people_payroll_rd_payroll_review_items', [runId], database);
        },
        guard174(key: string, value: "run", runId: string, companyId: string, revision: number, input_digest: string) { return nativePpGuard("pp_guard_run_evidence_revision", key, value, [runId, companyId, revision, input_digest]); },
        stageExportPayrollReviewEffect(exportId: string, runId: string, revision: number, fileKey: string, checksum: string, userId: string, now: number) { return nativePpStatement('people_payroll_stmt_36').bind(exportId, runId, revision, fileKey, checksum, userId, now); },
        readGetPayrollReviewFileRow(runId: string, revision: number, companyId: string) {
            return one<{ file_key: string; checksum_sha256: string }>('people_payroll_rd_payroll_review_file', [runId, revision, companyId]);
        },
        readCreatePaymentBatchDuplicate(companyId: string, sourceType: "contractor" | "payroll" | "expense", sourceId: string) { return one('people_payroll_rd_payment_batch_duplicate', [companyId, sourceType, sourceId]); },
        readCreatePaymentBatchSource(sourceId: string, companyId: string) {
            return one<{ id: string; status: string; currency: string }>('people_payroll_rd_payment_batch_source', [sourceId, companyId]);
        },
        readCreatePaymentBatchPosted(sourceId: string) {
            return nativePeoplePayrollReadAll<{ id: string; engagement_id: string; net_minor: number; currency: string; input_snapshot_json: string }>('people_payroll_rd_payment_batch_posted', [sourceId], database);
        },
        readCreatePaymentBatchInvoice(...args) { return payrollFinanceFacts(database).readCreatePaymentBatchInvoice(...args); },
        readCreatePaymentBatchBank(...args) { return payrollFinanceFacts(database).readCreatePaymentBatchBank(...args); },
        guard182(commandId: string, value: "posted-payroll-source", sourceId: string, companyId: string) { return nativePpGuard("pp_guard_posted_payroll_run", commandId, value, [sourceId, companyId]); },
        guard183(commandId: string, value: string, id: string, sourceId: string, net_minor: number, input_snapshot_json: string) { return nativePpGuard("pp_guard_posted_payroll_item", commandId, value, [id, sourceId, net_minor, input_snapshot_json]); },
        stageCreatePaymentBatchStatements(batchId: string, companyId: string, sourceType: "contractor" | "payroll", sourceId: string, currency: string, value: "draft", formatCode: string, total: number, value2: string | null, userId: string, now: number, now2: number) { return nativePpStatement('people_payroll_stmt_37').bind(batchId, companyId, sourceType, sourceId, currency, value, formatCode, total, value2, userId, now, now2); },
        guard185(...args) { return payrollFinanceFacts(database).guard185(...args); },
        guard186(commandId: string, value: "contractor-batch-unique", companyId: string, sourceId: string, batchId: string) { return nativePpGuard("pp_guard_contractor_batch_unique", commandId, value, [companyId, sourceId, batchId]); },
        stageCreatePaymentBatchEffect(...args) { return payrollFinanceFacts(database).stageCreatePaymentBatchEffect(...args); },
        stageCreatePaymentBatchEffect2(value: string, batchId: string, engagement_id: string | null, person_id: string | null, value2: string, value3: string, net_minor: number, currency: string) { return nativePpStatement('people_payroll_stmt_38').bind(value, batchId, engagement_id, person_id, value2, value3, net_minor, currency); },
        readPreparePaymentRetryBatch(batchId: string, companyId: string) {
            return one<{ source_type: string; source_id: string; status: string; version: number }>('people_payroll_rd_payment_batch_retry', [batchId, companyId]);
        },
        readPreparePaymentRetryFailed(batchId: string) {
            return one<{ count: number }>('people_payroll_rd_payment_batch_failed_count', [batchId]);
        },
        guard191(commandId: string, value: "batch-retry-version", batchId: string, companyId: string, expectedVersion: number) { return nativePpGuard("pp_guard_batch_retry_version", commandId, value, [batchId, companyId, expectedVersion]); },
        guard192(commandId: string, value: "batch-retry-items", batchId: string) { return nativePpGuard("pp_guard_batch_retry_items", commandId, value, [batchId]); },
        stagePreparePaymentRetryEffect(userId: string, now: number, batchId: string, companyId: string, expectedVersion: number) { return nativePpStatement('people_payroll_stmt_39').bind(userId, now, batchId, companyId, expectedVersion); },
        readApprovePaymentBatchBatch(batchId: string, companyId: string) {
            return one<{ status: string; version: number; source_type: string; created_by: string; retry_requested_by: string | null }>('people_payroll_rd_payment_batch_approve', [batchId, companyId]);
        },
        guard195(...args) { return payrollIdentityFacts(database, actor).guard195(...args); },
        stageApprovePaymentBatchEffect(userId: string, now: number, batchId: string, companyId: string, expectedVersion: number) { return nativePpStatement('people_payroll_stmt_40').bind(userId, now, batchId, companyId, expectedVersion); },
        stageApprovePaymentBatchEffect2(...args) { return payrollWorkflowFacts(database).stageApprovePaymentBatchEffect2(...args); },
        readExportPaymentBatchV2Batch(batchId: string, companyId: string) {
            return one<{ id: string; status: string; version: number; source_type: string; source_id: string; format_code: string; retry_requested_by: string | null }>('people_payroll_rd_payment_batch_export', [batchId, companyId]);
        },
        readExportPaymentBatchV2Items(batchId: string, eligibleStatus: "failed" | "outstanding") {
            return nativePeoplePayrollReadAll<{ id: string; reference: string; person_id: string | null; payee_name: string; amount_minor: number; currency: string; status: string }>('people_payroll_rd_payment_batch_export_items', [batchId, eligibleStatus], database);
        },
        readExportPaymentBatchV2Posted(source_id: string, reference: string, source_id2: string) {
            return one<{ id: string; engagement_id: string; net_minor: number; currency: string; input_snapshot_json: string }>('people_payroll_rd_payment_batch_export_posted', [source_id, reference, source_id2]);
        },
        guard201(commandId: string, value: string, source_id: string, id: string, id2: string, batchId: string, eligibleStatus: "failed" | "outstanding", reference: string, person_id: string, payee_name: string, amount_minor: number, currency: string, net_minor: number, currency2: string, input_snapshot_json: string) { return nativePpGuard("pp_guard_batch_export_item", commandId, value, [source_id, id, id2, batchId, eligibleStatus, reference, person_id, payee_name, amount_minor, currency, net_minor, currency2, input_snapshot_json]); },
        guard202(commandId: string, value: "batch-export-version", batchId: string, companyId: string, version: number) { return nativePpGuard("pp_guard_batch_export_version", commandId, value, [batchId, companyId, version]); },
        guard203(commandId: string, value: "batch-export-items", batchId: string, eligibleStatus: "failed" | "outstanding", length: number) { return nativePpGuard("pp_guard_batch_export_items", commandId, value, [batchId, eligibleStatus, length]); },
        guard204(commandId: string, value: "posted-payroll-source", source_id: string, companyId: string) { return nativePpGuard("pp_guard_posted_payroll_source", commandId, value, [source_id, companyId]); },
        stageExportPaymentBatchV2Effect(value: string, companyId: string, batchId: string, version: number, fileKey: string, checksum: string, length: number, total: number, userId: string, now: number) { return nativePpStatement('people_payroll_stmt_41').bind(value, companyId, batchId, version, fileKey, checksum, length, total, userId, now); },
        stageExportPaymentBatchV2Effect2(fileKey: string, checksum: string, now: number, now2: number, batchId: string, companyId: string, version: number) { return nativePpStatement('people_payroll_stmt_42').bind(fileKey, checksum, now, now2, batchId, companyId, version); },
        readConfirmPaymentBatchBatch(batchId: string, companyId: string) {
            return one<{ id: string; status: string; version: number; source_type: string; source_id: string; currency: string; bank_account_id: string | null }>('people_payroll_rd_payment_batch_confirm', [batchId, companyId]);
        },
        readConfirmPaymentBatchItems(batchId: string) {
            return nativePeoplePayrollReadAll<{ id: string; reference: string; status: string; amount_minor: number; engagement_id: string | null }>('people_payroll_rd_payment_batch_confirm_items', [batchId], database);
        },
        guard209(commandId: string, value: "payment-batch-version", batchId: string, companyId: string, version: number, status: string) { return nativePpGuard("pp_guard_batch_payment_version", commandId, value, [batchId, companyId, version, status]); },
        readConfirmPaymentBatchPosting(...args) { return payrollFinanceFacts(database).readConfirmPaymentBatchPosting(...args); },
        readConfirmPaymentBatchPayables(...args) { return payrollFinanceFacts(database).readConfirmPaymentBatchPayables(...args); },
        readConfirmPaymentBatchBankAccount(...args) { return payrollFinanceFacts(database).readConfirmPaymentBatchBankAccount(...args); },
        readConfirmPaymentBatchTransaction(...args) { return payrollFinanceFacts(database).readConfirmPaymentBatchTransaction(...args); },
        readConfirmPaymentBatchPeriods(...args) { return payrollFinanceFacts(database).readConfirmPaymentBatchPeriods(...args); },
        readConfirmPaymentBatchPayrollItem(source_id: string, engagement_id: string | null, amount_minor: number) { return one<PayrollPostingItem>('people_payroll_rd_payment_batch_confirm_item', [source_id, engagement_id, amount_minor]); },
        guard216(...args) { return payrollFinanceFacts(database).guard216(...args); },
        stageConfirmPaymentBatchEffect(value: string, companyId: string, batchId: string, id: string, id2: string, id3: string, userId: string, now: number) { return nativePpStatement('people_payroll_stmt_43').bind(value, companyId, batchId, id, id2, id3, userId, now); },
        stageConfirmPaymentBatchEffect2(...args) { return payrollFinanceFacts(database).stageConfirmPaymentBatchEffect2(...args); },
        stageConfirmPaymentBatchEffect3(value: "failed" | "settled", value2: string | null, value3: number | null, batchId: string, reference: string) { return nativePpStatement('people_payroll_stmt_44').bind(value, value2, value3, batchId, reference); },
        stageConfirmPaymentBatchEffect4(status: "partially_settled" | "settled", now: number, batchId: string, companyId: string) { return nativePpStatement('people_payroll_stmt_45').bind(status, now, batchId, companyId); },
        readGetPaymentFileBatch(batchId: string, companyId: string) {
            return one<{ file_key: string | null; file_checksum: string | null }>('people_payroll_rd_payment_batch_file', [batchId, companyId]);
        } };
    return { repository, pagedRuns:(companyId,cursor)=>readListPage<Record<string,string|number|null>&{id:string;page_key:string}>(database,{sql:ppRd36SinglePred("*,pay_date||':'||created_at::text page_key", "hr_payroll_runs", "company_id"),args:[companyId],cursor,descending:true,scope:[companyId,'payroll']}), clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, hash: sha256, authorize: requirePermission, prepare: async (holding) => { const resources = await holdingResources(holding); database = provided ?? resources.write; files = resources.files; }, commands: { replay: (...args) => replayCommand(database, ...args), commit: (...args) => nativePpCommit(database, ...args) }, environment: async () => (await runtimeEnv()).ERPX_ENVIRONMENT, simulationAdapterId: thaiHotelPayrollMockId, files: { put: (...args) => files.put(...args), get: (...args) => files.get(...args) }, organizationGuard: (...args) => fromNative(() => organizationGuard(database, ...args)), validateStaffOrganization: (...args) => fromNative(() => validateStaffOrganization(database, ...args)), prepareJournal: (...args) => fromNative(() => prepareJournal(database, ...args)), assertPayrollSourceFresh: (...args) => fromNative(() => assertPayrollSourceFresh(database, ...args)), payrollSourceGuards: (...args) => fromNative(() => payrollSourceGuards(database, ...args)), prepareAttachmentBinding: (...args) => fromNative(() => prepareAttachmentBinding(database, ...args)), snapshotMoney: (...args) => fromNative(() => snapshotMoney(database, ...args)), assertStatutoryRunReady: (...args) => fromNative(() => assertStatutoryRunReady(database, ...args)), thaiEvidenceForEmployee: (...args) => fromNative(() => thaiEvidenceForEmployee(database, ...args)), thaiEvidenceGuards: (...args) => thaiEvidenceGuards(database, ...args), thaiPackForRun: (...args) => fromNative(() => thaiPackForRun(database, ...args)), preparePayslipIssue: (...args) => fromNative(() => preparePayslipIssue(database, ...args)), assertPayrollRecoveryDeductionLimits: (...args) => fromNative(() => assertPayrollRecoveryDeductionLimits(database, ...args)), preparePayrollDeductionConsumption: (...args) => fromNative(() => preparePayrollDeductionConsumption(database, ...args)), directoryPerson: (actor, id, engagementId) => fromNative(() => directoryPerson(actor, id, engagementId, database)), canReadCompensation: canReadCompensation, canManagePeople: canManagePeople, recognizedThaiPack: recognizedThaiPack, calculateThaiHotelPayrollFixture: calculateThaiHotelPayrollFixture, isThaiHotelPayrollMockEnabled: isThaiHotelPayrollMockEnabled };
}
async function fromNative<Result>(run: () => Promise<Result> | Result): Promise<Result> {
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
export async function payrollCostAssignments(actor: WorkContext, engagementId: string) { return withPayrollPurchasedRead(actor, tx => invoke(() => createPeoplePayrollApplication(context(tx)).payrollCostAssignments(actor, engagementId))); }
export async function verifyPayrollCostAssignment(actor: WorkContext, assignmentId: string, input: z.infer<typeof payrollCostVerificationSchema>, commandId: string) { return withPayrollPurchasedCommand(actor, { key: commandId, operation: "people.cost-assignment.verify", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).verifyPayrollCostAssignment(actor, assignmentId, input, commandId))); }
/** Active pay-group options come only from the native owner read. No TS SQL or
 * planned-TS fallback: an absent or invalid native configuration fails closed. */
export async function nativePayGroups(actor: WorkContext): Promise<Record<string, unknown>[]> {
    const groups = await nativePayGroupOptions(undefined as unknown as SqlDatabase, actor.companyId, actor);
    return groups as unknown as Record<string, unknown>[];
}
export async function getPerson(actor: WorkContext, personId: string, engagementId?: string) { return withPeoplePurchasedRead(actor,"people.directory",async(tx,current)=>{const data=await invoke(()=>createPeoplePayrollApplication(context(tx)).getPerson(current,personId,engagementId)),workforcePurchase=await workforcePurchaseControls(current,tx);return {...data,...(workforcePurchase?{workforcePurchase}:{})};}); }
export async function peopleSummary(actor: WorkContext) { return withPeoplePurchasedRead(actor,"people.directory",async(tx,current)=>{const purchase=await peopleOverviewPurchases(tx,current);return invoke(()=>createPeoplePayrollApplication(context(tx)).peopleSummary(purchase["people.payroll"].history?current:{...current,iam:current.iam?{...current.iam,permissions:current.iam.permissions.filter(permission=>permission!=="payroll.read")}:current.iam}));}); }
export async function createPerson(actor: WorkContext, input: z.infer<typeof createPersonSchema>, id: string) { return withPeoplePurchasedCommand(actor,{key:id,operation:"people.person.create",capability:"people.directory",purpose:"new-work",permission:"people.manage",resultKind:"person"},tx=>invoke(()=>createPeoplePayrollApplication(context(tx)).createPerson(actor, input, id))); }
export async function createEngagement(actor: WorkContext, input: z.infer<typeof createEngagementSchema>, id: string) { return withPeoplePurchasedCommand(actor,{key:id,operation:"people.engagement.create",capability:"people.lifecycle",purpose:"new-work",permission:"people.manage",resultKind:"engagement",target:{kind:"person",id:input.personId}},tx=>invoke(()=>createPeoplePayrollApplication(context(tx)).createEngagement(actor, input, id))); }
export async function createCompensation(actor: WorkContext, input: z.infer<typeof compensationSchema>, key: string) { return withPeoplePurchasedCommand(actor,{key,operation:"people.compensation.create",capability:"people.directory",purpose:"new-work",permission:"people.manage",resultKind:"compensation",target:{kind:"engagement",id:input.engagementId}},tx=>invoke(()=>createPeoplePayrollApplication(context(tx)).createCompensation(actor, input, key))); }
export async function assignPayGroup(actor: WorkContext, engagementId: string, input: z.infer<typeof assignPayGroupSchema>, key: string) { return invoke(() => createPeoplePayrollApplication(context()).assignPayGroup(actor, engagementId, input, key)); }
export async function transitionCompensation(actor: WorkContext, compensationId: string, input: z.infer<typeof compensationTransitionSchema>, key: string) { return withPeoplePurchasedCommand(actor,{key,operation:"people.compensation.transition",capability:"people.directory",purpose:input.status==="approved"?"new-work":"settle-existing",permission:"people.compensation.approve",target:{kind:"compensation",id:compensationId}},tx=>invoke(()=>createPeoplePayrollApplication(context(tx)).transitionCompensation(actor, compensationId, input, key))); }
export async function transitionEngagement(actor: WorkContext, engagementId: string, input: z.infer<typeof engagementTransitionSchema>, key: string) { return withPeoplePurchasedCommand(actor,{key,operation:"people.engagement.transition",capability:"people.lifecycle",purpose:input.status==="active"?"new-work":"settle-existing",permission:"people.manage",target:{kind:"engagement",id:engagementId}},tx=>invoke(()=>createPeoplePayrollApplication(context(tx)).transitionEngagement(actor, engagementId, input, key))); }
export async function createTimeEntry(actor: WorkContext, input: z.infer<typeof timeEntrySchema>, key: string) { return withWorkforcePurchasedCommand(actor,{key,operation:"people.time.submit",purpose:"new-work",resultKind:"time"},tx=>invoke(() => createPeoplePayrollApplication(context(tx)).createTimeEntry(actor,input,key))); }
export async function updateTimeEntry(actor: WorkContext, entryId: string, input: z.infer<typeof timeEntryUpdateSchema>, key: string) { return withWorkforcePurchasedCommand(actor,{key,operation:"people.time.update",purpose:"new-work",target:{kind:"time",id:entryId}},tx=>invoke(() => createPeoplePayrollApplication(context(tx)).updateTimeEntry(actor,entryId,input,key))); }
export async function rejectTimeEntry(actor: WorkContext, entryId: string, input: z.infer<typeof timeEntryReviewSchema>, key: string) { return withWorkforcePurchasedCommand(actor,{key,operation:"people.time.reject",purpose:"settle-existing",permission:"people.time.manage",target:{kind:"time",id:entryId}},tx=>invoke(() => createPeoplePayrollApplication(context(tx)).rejectTimeEntry(actor,entryId,input,key))); }
export async function approveTimeEntry(actor: WorkContext, entryId: string, expectedVersion: number, key: string) { return withWorkforcePurchasedCommand(actor,{key,operation:"people.time.approve",purpose:"settle-existing",permission:"people.time.manage",target:{kind:"time",id:entryId}},tx=>invoke(() => createPeoplePayrollApplication(context(tx)).approveTimeEntry(actor,entryId,expectedVersion,key))); }
export async function createPayGroup(actor: WorkContext, input: z.infer<typeof payGroupSchema>, id: string) { return withPayrollPurchasedCommand(actor, { key: id, operation: "people.pay-group.create", purpose: "new-work" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).createPayGroup(actor, input, id))); }
export async function createCountryPack(actor: WorkContext, input: z.infer<typeof countryPackSchema>, id: string) { return withPayrollPurchasedCommand(actor, { key: id, operation: "people.country-pack.create", purpose: "new-work" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).createCountryPack(actor, input, id))); }
export async function listCountryPacks(actor: WorkContext) { return withPayrollPurchasedRead(actor, tx => invoke(() => createPeoplePayrollApplication(context(tx)).listCountryPacks(actor))); }
export async function transitionCountryPack(actor: WorkContext, packId: string, input: z.infer<typeof countryPackTransitionSchema>, commandId: string) { return withPayrollPurchasedCommand(actor, {key: commandId, operation: `people.country-pack.${input.status}`, purpose: "settle-existing"}, tx => invoke(() => createPeoplePayrollApplication(context(tx)).transitionCountryPack(actor, packId, input, commandId))); }
export async function prepareFinalPay(actor: WorkContext, input: z.infer<typeof finalPayPreparationSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "people.payroll.final-pay.prepare", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).prepareFinalPay(actor, input, key))); }
export async function requestPayrollAdvance(actor: WorkContext, input: z.infer<typeof payrollAdvanceRequestSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "people.payroll.advance.request", purpose: "new-work" }, tx => invoke(() => createPeoplePayrollApplication(context(tx, actor)).requestPayrollAdvance(actor, input, key))); }
export async function decidePayrollAdvance(actor: WorkContext, advanceId: string, input: z.infer<typeof payrollAdvanceDecisionSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: `people.payroll.advance.${input.action}`, purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).decidePayrollAdvance(actor, advanceId, input, key))); }
export async function payrollAdvancePage(actor: WorkContext) { return withPayrollPurchasedRead(actor, tx => invoke(() => createPeoplePayrollApplication(context(tx)).payrollAdvancePage(actor))); }
export async function payrollAdvanceAlertTarget(db: SqlDatabase, companyId: string, userId: string, advanceId: string, now = Date.now()) { return invoke(() => createPeoplePayrollApplication(context(db)).payrollAdvanceAlertTarget(companyId, userId, advanceId, now)); }
export async function payrollPostingOptions(actor: WorkContext) { return withPayrollPurchasedRead(actor, tx => invoke(() => createPeoplePayrollApplication(context(tx)).payrollPostingOptions(actor))); }
export async function savePayrollAccountMapping(actor: WorkContext, payGroupId: string, input: z.infer<typeof payrollAccountMappingSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "people.payroll.mapping.save", purpose: "new-work" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).savePayrollAccountMapping(actor, payGroupId, input, key))); }
export async function approvePayrollAccountMapping(actor: WorkContext, mappingId: string, expectedVersion: number, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "people.payroll.mapping.approve", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).approvePayrollAccountMapping(actor, mappingId, expectedVersion, key))); }
export async function previewPayrollAccounting(actor: WorkContext, runId: string, input: z.infer<typeof payrollPostSchema>) { return withPayrollPurchasedRead(actor, tx => invoke(() => createPeoplePayrollApplication(context(tx)).previewPayrollAccounting(actor, runId, input))); }
export async function requestPayrollCorrection(actor: WorkContext, runId: string, input: z.infer<typeof payrollCorrectionRequestSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "people.payroll.correction.request", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx, actor)).requestPayrollCorrection(actor, runId, input, key))); }
export async function decidePayrollCorrection(actor: WorkContext, correctionId: string, input: z.infer<typeof payrollCorrectionDecisionSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: `people.payroll.correction.${input.action}`, purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).decidePayrollCorrection(actor, correctionId, input, key))); }
export async function payrollCorrectionAlertTarget(db: SqlDatabase, companyId: string, userId: string, correctionId: string, now = Date.now()) { return invoke(() => createPeoplePayrollApplication(context(db)).payrollCorrectionAlertTarget(companyId, userId, correctionId, now)); }
export async function exportPayrollReview(actor: WorkContext, runId: string, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "people.payroll.review-export", purpose: "history" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).exportPayrollReview(actor, runId, key))); }
export async function getPayrollReviewFile(actor: WorkContext, runId: string, revision: number) { return withPayrollPurchasedRead(actor, tx => invoke(() => createPeoplePayrollApplication(context(tx)).getPayrollReviewFile(actor, runId, revision))); }
export async function createPaymentBatch(actor: WorkContext, input: z.infer<typeof paymentBatchSchema>, commandId: string) { return input.sourceType === "payroll" ? withPayrollPurchasedCommand(actor, { key: commandId, operation: "people.payment-batch.create", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).createPaymentBatch(actor, input, commandId))) : invoke(() => createPeoplePayrollApplication(context()).createPaymentBatch(actor, input, commandId)); }
export async function preparePaymentRetry(actor: WorkContext, batchId: string, expectedVersion: number, commandId: string) { return withPayrollPaymentCommand(actor, batchId, { key: commandId, operation: "people.payment-batch.retry", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).preparePaymentRetry(actor, batchId, expectedVersion, commandId))); }
export async function approvePaymentBatch(actor: WorkContext, batchId: string, expectedVersion: number, commandId: string) { return withPayrollPaymentCommand(actor, batchId, { key: commandId, operation: "people.payment-batch.approve", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).approvePaymentBatch(actor, batchId, expectedVersion, commandId))); }
export async function exportPaymentBatch(actor: WorkContext, batchId: string, commandId: string) { return withPayrollPaymentCommand(actor, batchId, { key: commandId, operation: "people.payment-batch.export", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).exportPaymentBatch(actor, batchId, commandId))); }
export async function confirmPaymentBatch(actor: WorkContext, batchId: string, input: z.infer<typeof paymentConfirmationSchema>, commandId: string) { return withPayrollPaymentCommand(actor, batchId, { key: commandId, operation: "people.payment-batch.confirm", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).confirmPaymentBatch(actor, batchId, input, commandId))); }
export async function importSyntheticPaymentResults(actor: WorkContext, batchId: string, csv: string, commandId: string) { return withPayrollPaymentCommand(actor, batchId, { key: commandId, operation: "people.payment-batch.confirm", purpose: "settle-existing" }, tx => invoke(() => createPeoplePayrollApplication(context(tx)).importSyntheticPaymentResults(actor, batchId, csv, commandId))); }
export async function getPaymentFile(actor: WorkContext, batchId: string) { return withPayrollPaymentRead(actor, batchId, tx => invoke(() => createPeoplePayrollApplication(context(tx)).getPaymentFile(actor, batchId))); }
export async function calculatePayrollItemForSystem(write: SqlDatabase, run: PayrollStatutoryRun, engagement: {
    id: string;
    version: number;
    person_id: string;
    worker_type: string;
    employment_type: string;
    start_date: string;
    end_date: string | null;
    job_title: string;
}, policy: {
    overtimeMultiplierBps: number;
    prorationMethod: "calendar_days" | "none";
}, useSimulationAdapter: boolean) { return invoke(() => createPeoplePayrollApplication(context(write)).calculateItem(run, engagement, policy, useSimulationAdapter)); }
export async function payrollRunsPage(actor:WorkContext,cursor?:string){return withPayrollPurchasedRead(actor,tx=>invoke(()=>createPeoplePayrollApplication(context(tx)).payrollRunsPage(actor,cursor)));}
function scopeRead(actor: WorkContext): unknown[] {
    const id = actor.departmentId ?? actor.branchId ?? actor.companyId;
    return [actor.companyId, actor.departmentId ? 'department' : actor.branchId ? 'branch' : 'company', id];
}

/** Accepted-hire prerequisite only. The original application retains its SQL,
 * payroll.prepare check, native identity and result. Its original receipts bind
 * this complete source envelope, including all original pay-group fields. */
export async function createHireHandoffPayGroup(actor:WorkContext,handoffId:string,raw:unknown,key:string):Promise<HireHandoffPayGroupResult>{
 const input=hireHandoffPayGroupSchema.parse(raw),envelope=hireHandoffPayGroupEnvelope(handoffId,input);
 const result=await withHireHandoffPayGroupCommand(actor,handoffId,input,key,async database=>{
  const ports=context(database),commands=ports.commands;
  ports.hash=value=>sha256(JSON.stringify([envelope,value]));
  ports.commands={
   replay<Result>(current:WorkContext,id:string,operation:string,recordId:string){if(id!==key||operation!=='people.pay-group.create')throw new ApiError(503,'HIRE_PAY_GROUP_COMPOSITION_REQUIRED','Use the original accepted-hire pay-group operation.');return commands.replay<Result>(current,id,operation,recordId,envelope);},
   commit<Result>(current:WorkContext,id:string,operation:string,_value:unknown,recordId:string,version:number,result:Result,effects:SqlStatement[]){if(id!==key||operation!=='people.pay-group.create')throw new ApiError(503,'HIRE_PAY_GROUP_COMPOSITION_REQUIRED','Use the original accepted-hire pay-group operation.');return commands.commit<Result>(current,id,operation,envelope,recordId,version,result,effects);},
  };
  return invoke(()=>createPeoplePayrollApplication(ports).createPayGroup(actor,input.input,key));
 });
 return {id:result.id,handoffId,status:'active',currency:input.input.currency};
}
