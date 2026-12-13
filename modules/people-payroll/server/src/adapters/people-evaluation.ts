import { nativePpGuard, nativePpLock, nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import { PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL } from './pp-read-tail-r19-sources';
import{nativeEvaluationReadRepository}from '@erpx/people-payroll-server/adapters/people-evaluation-read';
import {evaluationEngagementTimezone,evaluationPayBasisRow} from './people-evaluation-native-read';
import {requirePerformanceHistory,withPerformancePurchasedRead,performanceDefinitionPurpose,withPerformancePurchasedCommand,performancePurchaseControls} from '@erpx/people-payroll-server/adapters/performance-purchases';
import {peopleEvaluationStaffWorkFacts} from '@erpx/operations-server/public/people-evaluation-work-facts';
import "server-only";
import { type Compensation, type DefinitionKind } from "@erpx/people-payroll-ui/lib/people-evaluation";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import {nativePpCommit} from '@erpx/people-payroll-server/adapters/native-people-payroll-commit';
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { captureJobAuthority } from "@erpx/identity-access-server/public/iam-jobs";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { iamMutationGuards } from "@erpx/identity-access-server/public/iam-store";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import {snapshotMoney} from '@erpx/finance-server/public/company-money';
import { attachmentLinkStatus } from '@erpx/files-server/public/attachments/service';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { type Row, type AssessmentRow, type EvaluationEmployee, createEvaluationQuerySchema } from '@erpx/people-payroll-server/domain/people-evaluation';
import { createPeopleEvaluationApplication, type PeopleEvaluationRepository } from '@erpx/people-payroll-server/application/people-evaluation';
export type {EvaluationQuery, EvaluationRow} from "@erpx/people-payroll-server/domain/people-evaluation";
import type {EvaluationWorkspace as NativeEvaluationWorkspace} from '@erpx/people-payroll-server/application/people-evaluation';
export type EvaluationWorkspace=NativeEvaluationWorkspace&{purchase?:{newWork:boolean;settleExisting:boolean;history:boolean;revision:string}};
import { peopleEvaluationWorkflowFacts } from '@erpx/workflow-server/public/people-evaluation-facts';
import { peopleEvaluationOrganizationFacts } from '@erpx/organization-server/public/people-evaluation-facts';
import { peopleEvaluationOperationsFacts } from '@erpx/operations-server/public/people-evaluation-facts';
import { peopleEvaluationIdentityAccessFacts } from '@erpx/identity-access-server/public/people-evaluation-facts';
import { peopleEvaluationFilesFacts } from '@erpx/files-server/public/people-evaluation-facts';
import { peopleEvaluationProjectsFacts } from '@erpx/projects-server/public/people-evaluation-facts';
import { peopleEvaluationLearningFacts } from '@erpx/learning-server/public/people-evaluation-facts';
export const evaluationQuerySchema = createEvaluationQuerySchema(new Date().getUTCFullYear());
function application(provided?: SqlDatabase, actor?: WorkContext) {
    let database = provided!;
    const one = async <T>(kind: string, values: readonly unknown[]): Promise<T | null> =>
        (await nativePeoplePayrollReadAll<T>(kind, values, database)).results[0] ?? null;
    const repository: PeopleEvaluationRepository<SqlStatement> = { stageEvaluationAuthorityEffect(...args){return nativeEvaluationReadRepository(database).stageEvaluationAuthorityEffect(...args);},
        readEvaluationEmployeesRows(...args){return nativeEvaluationReadRepository(database).readEvaluationEmployeesRows(...args);},
        readEvaluationDefinitionRow(...args){return nativeEvaluationReadRepository(database).readEvaluationDefinitionRow(...args);},
        readEvaluationTodayGroup(engagementId: string) {
            return evaluationEngagementTimezone(database, engagementId);
        },
        readSaveEvaluationDefinitionPosition(...args) { return peopleEvaluationOrganizationFacts(database, actor).readSaveEvaluationDefinitionPosition(...args); },
        readSaveEvaluationDefinitionEffect(...args) { return peopleEvaluationOrganizationFacts(database, actor).readSaveEvaluationDefinitionEffect(...args); },
        guard7(key: string, value: "unique-cycle", companyId: string, id: string, year: number) { return nativePpGuard("pp_guard_eval_unique_cycle", key, value, [companyId, id, year]); },
        stageSaveEvaluationDefinitionEffect(value: string) { return nativePpLock("pp_lock_advisory", [value]); },
        guard9(key: string, value: "criteria-version", id: string, companyId: string, kind: "skill" | "benchmark" | "policy" | "role" | "band" | "cycle", expectedVersion: number) { return nativePpGuard("pp_guard_eval_def_kind_version", key, value, [id, companyId, kind, expectedVersion]); },
        stageSaveEvaluationDefinitionEffect2(value: string, userId: string, reason: string, now: number, id: string) { return nativePpStatement('people_eval_stmt_1').bind(value, userId, reason, now, id); },
        stageSaveEvaluationDefinitionEffect3(id: string, companyId: string, kind: "skill" | "benchmark" | "policy" | "role" | "band" | "cycle", value: string, userId: string, userId2: string, reason: string, now: number, now2: number) { return nativePpStatement('people_eval_stmt_2').bind(id, companyId, kind, value, userId, userId2, reason, now, now2); },
        readEvaluationWorkspaceDefinitions(companyId: string) {
            return nativePeoplePayrollReadAll<{ id: string; kind: DefinitionKind; version: number; payload_json: string; updated_at: number }>('people_payroll_rd_evaluation_definitions', [companyId], database);
        },
        readEvaluationWorkspaceAssessments(companyId: string, id: string, date: string) { return nativePeoplePayrollReadAll<AssessmentRow>('people_payroll_rd_evaluation_assessments', [companyId, id, date], database); },
        readEvaluationWorkspaceWages(id: string, date: string, date2: string) { return nativePeoplePayrollReadAll<Compensation>('people_payroll_rd_eval_workspace_wages', [id, date, date2], database); },
        readEvaluationWorkspaceBasisRow(id: string, companyId: string, date: string) {
            return evaluationPayBasisRow(database, id, companyId, date);
        },
        readEvaluationWorkspacePositions(...args) { return peopleEvaluationOrganizationFacts(database, actor).readEvaluationWorkspacePositions(...args); },
        readEvaluationWorkspaceLevels(...args) { return peopleEvaluationOrganizationFacts(database, actor).readEvaluationWorkspaceLevels(...args); },
        readImportEvaluationMarketLevels(...args) { return peopleEvaluationOrganizationFacts(database, actor).readImportEvaluationMarketLevels(...args); },
        stageImportEvaluationMarketEffect(value: string, companyId: string, value2: string, userId: string, userId2: string, reason: string, now: number, now2: number) { return nativePpStatement('people_eval_stmt_3').bind(value, companyId, value2, userId, userId2, reason, now, now2); },
        readEvaluationAssessmentRow(...args){return nativeEvaluationReadRepository(database).readEvaluationAssessmentRow(...args);},
        readValidateEvaluationRolePeriodHistory(...args) { return peopleEvaluationOperationsFacts(database).readValidateEvaluationRolePeriodHistory(...args); },
        readValidateEvaluationRolePeriodZone(id: string) {
            return evaluationEngagementTimezone(database, id);
        },
        stageCreateEvaluationAssessmentEffect(id: string) { return nativePpLock("pp_lock_engagement", [id]); },
        guard24(key: string, value: "engagement-version", id: string, companyId: string, version: number) { return nativePpGuard("pp_guard_eval_engagement_company_version", key, value, [id, companyId, version]); },
        stageCreateEvaluationAssessmentEffect2(id: string) { return nativePpLock("pp_lock_definition", [id]); },
        guard26(key: string, value: "cycle-open", cycleId: string, version: number) { return nativePpGuard("pp_guard_eval_def_open", key, value, [cycleId, version]); },
        guard27(key: string, value: "period-overlap", id: string, cycleId: string, periodEnd: string, periodStart: string) { return nativePpGuard("pp_guard_eval_period_overlap", key, value, [id, cycleId, periodEnd, periodStart]); },
        stageCreateEvaluationAssessmentEffect3(id: string, companyId: string, id2: string, cycleId: string, id3: string, version: number, periodStart: string, periodEnd: string, value: string, userId: string, reason: string, now: number, now2: number) { return nativePpStatement('people_eval_stmt_4').bind(id, companyId, id2, cycleId, id3, version, periodStart, periodEnd, value, userId, reason, now, now2); },
        readSaveEvaluationAssessmentEvidence(assessmentId: string, companyId: string) {
            return nativePeoplePayrollReadAll<{ id: string; observed_on: string }>('people_payroll_rd_evaluation_evidence_projection', [assessmentId, companyId], database);
        },
        stageSaveEvaluationAssessmentGuards(id: string) { return nativePpLock("pp_lock_engagement", [id]); },
        guard31(key: string, value: "engagement-version", id: string, version: number) { return nativePpGuard("pp_guard_eval_engagement_version", key, value, [id, version]); },
        guard32(key: string, value: "period-overlap", id: string, cycle_id: string, assessmentId: string, periodEnd: string, periodStart: string) { return nativePpGuard("pp_guard_eval_period_overlap_update", key, value, [id, cycle_id, assessmentId, periodEnd, periodStart]); },
        stageSaveEvaluationAssessmentGuards2(assessmentId: string) { return nativePpLock("pp_lock_assessment", [assessmentId]); },
        stageSaveEvaluationAssessmentGuards3(id: string) { return nativePpLock("pp_lock_definition", [id]); },
        guard35(key: string, value: "cycle-open", cycle_id: string, version: number) { return nativePpGuard("pp_guard_eval_def_open", key, value, [cycle_id, version]); },
        guard36(key: string, value: "assessment-version", assessmentId: string, expectedVersion: number, status: string) { return nativePpGuard("pp_guard_eval_assessment_version_status", key, value, [assessmentId, expectedVersion, status]); },
        stageSaveEvaluationAssessmentEffect(periodStart: string, periodEnd: string, value: string, userId: string, userId2: string, reason: string, now: number, assessmentId: string) { return nativePpStatement('people_eval_stmt_5').bind(periodStart, periodEnd, value, userId, userId2, reason, now, assessmentId); },
        readTransitionEvaluationAssessmentEffect(...args) { return peopleEvaluationIdentityAccessFacts(database).readTransitionEvaluationAssessmentEffect(...args); },
        readTransitionEvaluationAssessmentEffect2(...args) { return peopleEvaluationIdentityAccessFacts(database).readTransitionEvaluationAssessmentEffect2(...args); },
        stageTransitionEvaluationAssessmentEffect(id: string) { return nativePpLock("pp_lock_engagement", [id]); },
        guard41(key: string, value: "engagement-version", id: string, version: number) { return nativePpGuard("pp_guard_eval_engagement_version", key, value, [id, version]); },
        stageTransitionEvaluationAssessmentEffect2(assessmentId: string) { return nativePpLock("pp_lock_assessment", [assessmentId]); },
        guard43(key: string, value: "assessment-version", assessmentId: string, expectedVersion: number, status: string) { return nativePpGuard("pp_guard_eval_assessment_version_status", key, value, [assessmentId, expectedVersion, status]); },
        stageTransitionEvaluationAssessmentEffect3(id: string) { return nativePpLock("pp_lock_definition", [id]); },
        guard45(key: string, value: "cycle-open", cycle_id: string, version: number) { return nativePpGuard("pp_guard_eval_def_open", key, value, [cycle_id, version]); },
        guard46(key: string, value: "no-pay-draft", assessmentId: string) { return nativePpGuard("pp_guard_eval_draft_not_draft", key, value, [assessmentId]); },
        stageTransitionEvaluationAssessmentEffect4(value: string, userId: string, value2: string | null, value3: string, reason: string, now: number, assessmentId: string) { return nativePpStatement('people_eval_stmt_6').bind(value, userId, value2, value3, reason, now, assessmentId); },
        readEvaluationDetailEvidence(assessmentId: string, companyId: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_evaluation_detail_evidence', [assessmentId, companyId], database); },
        readEvaluationDetailHistory(assessmentId: string, companyId: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_evaluation_detail_history', [assessmentId, companyId], database); },
        readEvaluationDetailSalary(id: string) { return nativePeoplePayrollReadAll<Compensation>('people_payroll_rd_eval_detail_salary', [id], database); },
        readEvaluationDetailSalary2(assessmentId: string, companyId: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_evaluation_detail_salary', [assessmentId, companyId], database); },
        readEvaluationDetailFiles(...args) { return peopleEvaluationFilesFacts(database).readEvaluationDetailFiles(...args); },
        readEvaluationEvidenceSourcesTasksprojectslearning(...args) { return peopleEvaluationStaffWorkFacts(database).readEvaluationEvidenceSourcesTasksprojectslearning(...args); },
        readEvaluationEvidenceSourcesTasksprojectslearning2(...args) { return peopleEvaluationProjectsFacts(database).readEvaluationEvidenceSourcesTasksprojectslearning2(...args); },
        readEvaluationEvidenceSourcesTasksprojectslearning3(...args) { return peopleEvaluationLearningFacts(database).readEvaluationEvidenceSourcesTasksprojectslearning3(...args); },
        readAddEvaluationEvidenceLink(...args) { return peopleEvaluationFilesFacts(database).readAddEvaluationEvidenceLink(...args); },
        stageAddEvaluationEvidenceEffect(id: string) { return nativePpLock("pp_lock_engagement", [id]); },
        guard58(key: string, value: "engagement-version", id: string, version: number) { return nativePpGuard("pp_guard_eval_engagement_version", key, value, [id, version]); },
        stageAddEvaluationEvidenceEffect2(assessmentId: string) { return nativePpLock("pp_lock_assessment", [assessmentId]); },
        guard60(key: string, value: "assessment-version", assessmentId: string, expectedVersion: number, status: string) { return nativePpGuard("pp_guard_eval_assessment_version_status", key, value, [assessmentId, expectedVersion, status]); },
        stageAddEvaluationEvidenceEffect3(id: string) { return nativePpLock("pp_lock_definition", [id]); },
        guard62(key: string, value: "cycle-open", cycle_id: string, version: number) { return nativePpGuard("pp_guard_eval_def_open", key, value, [cycle_id, version]); },
        stageAddEvaluationEvidenceEffect4(id: string, companyId: string, assessmentId: string, sourceType: "file" | "kpi" | "task" | "project" | "learning", sourceId: string | null, description: string, observedOn: string, value: string, userId: string, now: number) { return nativePpStatement('people_eval_stmt_7').bind(id, companyId, assessmentId, sourceType, sourceId, description, observedOn, value, userId, now); },
        stageAddEvaluationEvidenceEffect5(userId: string, userId2: string, now: number, assessmentId: string) { return nativePpStatement('people_eval_stmt_8').bind(userId, userId2, now, assessmentId); },
        readReadEvaluationEvidenceEvidence(evidenceId: string, companyId: string) { return one<Row>('people_payroll_rd_evaluation_evidence_by_id', [evidenceId, companyId]); },
        stageConfirmEvaluationPayBasisEffect(engagementId: string) { return nativePpLock("pp_lock_engagement", [engagementId]); },
        guard67(key: string, value: "engagement-version", engagementId: string, version: number) { return nativePpGuard("pp_guard_eval_engagement_version", key, value, [engagementId, version]); },
        guard68(key: string, value: "basis-version", engagementId: string, expectedVersion: number) { return nativePpGuard("pp_guard_eval_basis_version", key, value, [engagementId, expectedVersion]); },
        stageConfirmEvaluationPayBasisEffect2(engagementId: string, companyId: string, value: number, effectiveFrom: string, value2: string, userId: string, now: number) { return nativePpStatement('people_eval_stmt_9').bind(engagementId, companyId, value, effectiveFrom, value2, userId, now); },
        readCreateEvaluationCompensationDraftE(id: string, companyId: string) {
            return one<{ pay_group_id: string | null; status: string }>('people_payroll_rd_evaluation_engagement', [id, companyId]);
        },
        readCreateEvaluationCompensationDraftLastRun(companyId: string, pay_group_id: string) {
            return one<{ period_end: string }>('people_payroll_rd_evaluation_last_run', [companyId, pay_group_id]);
        },
        readCreateEvaluationCompensationDraftWages(id: string, effectiveFrom: string, effectiveFrom2: string) { return nativePeoplePayrollReadAll<Compensation & { components_json: string }>('people_payroll_rd_eval_draft_wages', [id, effectiveFrom, effectiveFrom2], database); },
        readCreateEvaluationCompensationDraftBasis(id: string, companyId: string, effectiveFrom: string) {
            return evaluationPayBasisRow(database, id, companyId, effectiveFrom);
        },
        stageCreateEvaluationCompensationDraftEffect(id: string) { return nativePpLock("pp_lock_engagement", [id]); },
        guard75(key: string, value: "assessment-confirmed", assessmentId: string, expectedVersion: number) { return nativePpGuard("pp_guard_eval_assessment_confirmed", key, value, [assessmentId, expectedVersion]); },
        guard76(key: string, value: "wage-version", id: string, value2: number) { return nativePpGuard("pp_guard_eval_compensation_approved", key, value, [id, value2]); },
        guard77(key: string, value: "engagement-version", id: string, version: number) { return nativePpGuard("pp_guard_eval_active_engagement", key, value, [id, version]); },
        stageCreateEvaluationCompensationDraftEffect2(compId: string, id: string, effectiveFrom: string, effective_to: string | null, pay_frequency: string, base: number, hourly_rate: number, daily_rate: number, standard_daily_hours: number, expected_hours: number, currency: string, components_json: string, userId: string, now: number, now2: number) { return nativePpStatement('people_eval_stmt_10').bind(compId, id, effectiveFrom, effective_to, pay_frequency, base, hourly_rate, daily_rate, standard_daily_hours, expected_hours, currency, components_json, userId, now, now2); },
        stageCreateEvaluationCompensationDraftEffect3(id: string, companyId: string, assessmentId: string, expectedVersion: number, compId: string, id2: string, version: number, version2: number, id3: string, version3: number, version4: number, reason: string, userId: string, now: number, now2: number, value: string, value2: string) { return nativePpStatement('people_eval_stmt_11').bind(id, companyId, assessmentId, expectedVersion, compId, id2, version, version2, id3, version3, version4, reason, userId, now, now2, value, value2); },
        readApproveEvaluationCompensationDraft(draftId: string, companyId: string) { return one<Row>('people_payroll_rd_evaluation_compensation_draft', [draftId, companyId]); },
        readApproveEvaluationCompensationEffect(...args) { return peopleEvaluationIdentityAccessFacts(database).readApproveEvaluationCompensationEffect(...args); },
        stageApproveEvaluationCompensationEffect(id: string) { return nativePpLock("pp_lock_engagement", [id]); },
        stageApproveEvaluationCompensationEffect2(id: string) { return nativePpLock("pp_lock_compensation_engagement", [id]); },
        guard84(key: string, value: "pay-draft-version", draftId: string, expectedVersion: number) { return nativePpGuard("pp_guard_eval_draft_version", key, value, [draftId, expectedVersion]); },
        guard85(key: string, value: "assessment-version", id: string, value2: number) { return nativePpGuard("pp_guard_eval_assessment_confirmed", key, value, [id, value2]); },
        guard86(key: string, value: "engagement-version", id: string, value2: number) { return nativePpGuard("pp_guard_eval_active_engagement", key, value, [id, value2]); },
        guard87(key: string, value: "basis-version", id: string, effective: string, value2: number) { return nativePpGuard("pp_guard_eval_basis_effective", key, value, [id, effective, value2]); },
        guard88(key: string, value: "policy-version", value2: string, companyId: string, value3: number) { return nativePpGuard("pp_guard_eval_policy_confirmed", key, value, [value2, companyId, value3]); },
        guard89(key: string, value: "previous-version", value2: string, value3: number, effective: string, effective2: string) { return nativePpGuard("pp_guard_eval_previous_wage", key, value, [value2, value3, effective, effective2]); },
        guard90(key: string, value: "new-wage-version", value2: string, value3: 1) { return nativePpGuard("pp_guard_eval_compensation_draft", key, value, [value2, value3]); },
        guard91(key: string, value: "proposed-pay-snapshot", draftId: string) { return nativePpGuard("pp_guard_eval_proposed_snapshot", key, value, [draftId]); },
        guard92(key: string, value: "no-published-payroll", id: string, effective: string) { return nativePpGuard("pp_guard_eval_no_published_payroll", key, value, [id, effective]); },
        guard93(key: string, value: "no-other-wage", id: string, value2: string, value3: string, effective: string) { return nativePpGuard("pp_guard_eval_no_other_wage", key, value, [id, value2, value3, effective]); },
        stageApproveEvaluationCompensationEffect3(value: string, now: number, previous_id: unknown) { return nativePpStatement('people_eval_stmt_12').bind(value, now, previous_id); },
        stageApproveEvaluationCompensationEffect4(userId: string, now: number, compensation_id: unknown) { return nativePpStatement('people_eval_stmt_13').bind(userId, now, compensation_id); },
        stageApproveEvaluationCompensationEffect5(userId: string, reason: string, now: number, draftId: string) { return nativePpStatement('people_eval_stmt_14').bind(userId, reason, now, draftId); },
        stageApproveEvaluationCompensationEffect6(...args) { return peopleEvaluationWorkflowFacts(database).stageApproveEvaluationCompensationEffect6(...args); },
        readCancelEvaluationCompensationDraft(draftId: string, companyId: string) { return one<Row>('people_payroll_rd_evaluation_compensation_draft_by_id', [draftId, companyId]); },
        stageCancelEvaluationCompensationEffect(id: string) { return nativePpLock("pp_lock_engagement", [id]); },
        guard100(key: string, value: "engagement-version", id: string, version: number) { return nativePpGuard("pp_guard_eval_engagement_version", key, value, [id, version]); },
        stageCancelEvaluationCompensationEffect2(draftId: string) { return nativePpLock("pp_lock_compensation_draft", [draftId]); },
        guard102(key: string, value: "pay-draft-version", draftId: string, expectedVersion: number) { return nativePpGuard("pp_guard_eval_draft_version", key, value, [draftId, expectedVersion]); },
        guard103(key: string, value: "unapproved-pay", value2: string) { return nativePpGuard("pp_guard_eval_compensation_unapproved", key, value, [value2]); },
        stageCancelEvaluationCompensationEffect3(now: number, compensation_id: unknown) { return nativePpStatement('people_eval_stmt_15').bind(now, compensation_id); },
        stageCancelEvaluationCompensationEffect4(reason: string, now: number, draftId: string) { return nativePpStatement('people_eval_stmt_16').bind(reason, now, draftId); } };
    return createPeopleEvaluationApplication({ repository, clock: { now: Date.now }, ids: { newId: () => crypto.randomUUID() }, authorize: requirePermission, prepare: async (holding) => {
            if (!provided)
                database = (await holdingResources(holding)).write;
        }, commands: { replay: (...args) => replayCommand(database, ...args), commit: (...args) => nativePpCommit(database, ...args) }, querySchema: evaluationQuerySchema, batch: (effects, context) => executeWithNativeEffects(database, effects, {db:database, ...context}), purchasedHistory: actor=>fromNative(()=>requirePerformanceHistory(database,actor)), captureAuthority: (...args) => fromNative(() => captureJobAuthority(database, ...args)), authorityGuards: (...args) => iamMutationGuards(database, ...args), snapshotMoney: (...args) => fromNative(() => snapshotMoney(database, ...args)), attachmentLinkStatus: (...args) => fromNative(() => attachmentLinkStatus(database, ...args)) });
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

export async function saveEvaluationDefinition(actor: WorkContext, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.criteria.save',purpose:database=>performanceDefinitionPurpose(database,actor,raw)},(database,current)=>invoke(()=>application(database, actor).saveEvaluationDefinition(current, raw, key))); }
export async function evaluationWorkspace(actor: WorkContext, raw: unknown = {},provided?:SqlDatabase):Promise<EvaluationWorkspace> { return withPerformancePurchasedRead(actor,async database=>{const workspace=await invoke(()=>application(database, actor).evaluationWorkspace(actor, raw)),purchase=await performancePurchaseControls(actor,database);return purchase?{...workspace,purchase}:workspace;},provided); }
export async function importEvaluationMarket(actor: WorkContext, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.market.import',purpose:'new-work'},(database,current)=>invoke(()=>application(database, actor).importEvaluationMarket(current, raw, key))); }

export async function createEvaluationAssessment(actor: WorkContext, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.assessment.create',purpose:'new-work'},(database,current)=>invoke(()=>application(database, actor).createEvaluationAssessment(current, raw, key))); }
export async function saveEvaluationAssessment(actor: WorkContext, assessmentId: string, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.assessment.save',purpose:'new-work'},(database,current)=>invoke(()=>application(database, actor).saveEvaluationAssessment(current, assessmentId, raw, key))); }
export async function transitionEvaluationAssessment(actor: WorkContext, assessmentId: string, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.assessment.transition',purpose:raw&&typeof raw==='object'&&'action' in raw&&raw.action==='reopen'?'new-work':'settle-existing'},(database,current)=>invoke(()=>application(database, actor).transitionEvaluationAssessment(current, assessmentId, raw, key))); }
export async function evaluationDetail(actor: WorkContext, assessmentId: string,provided?:SqlDatabase) { return withPerformancePurchasedRead(actor,database=>invoke(()=>application(database, actor).evaluationDetail(actor, assessmentId)),provided); }
async function evaluationEvidenceSources(db: SqlDatabase, actor: WorkContext, employee: EvaluationEmployee, sourceId: string | null = null) { return withPerformancePurchasedRead(actor,database=>invoke(()=>application(database, actor).evaluationEvidenceSources(actor, employee, sourceId)),db); }
export async function addEvaluationEvidence(actor: WorkContext, assessmentId: string, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.evidence.add',purpose:'settle-existing'},(database,current)=>invoke(()=>application(database, actor).addEvaluationEvidence(current, assessmentId, raw, key))); }
export async function readEvaluationEvidence(actor: WorkContext, evidenceId: string,provided?:SqlDatabase) { return withPerformancePurchasedRead(actor,database=>invoke(()=>application(database, actor).readEvaluationEvidence(actor, evidenceId)),provided); }
export async function confirmEvaluationPayBasis(actor: WorkContext, engagementId: string, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.basis.confirm',purpose:'new-work'},(database,current)=>invoke(()=>application(database, actor).confirmEvaluationPayBasis(current, engagementId, raw, key))); }
export async function createEvaluationCompensationDraft(actor: WorkContext, assessmentId: string, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.compensation.create',purpose:'new-work'},(database,current)=>invoke(()=>application(database, actor).createEvaluationCompensationDraft(current, assessmentId, raw, key))); }
export async function approveEvaluationCompensation(actor: WorkContext, draftId: string, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.compensation.approve',purpose:'settle-existing'},(database,current)=>invoke(()=>application(database, actor).approveEvaluationCompensation(current, draftId, raw, key))); }
export async function cancelEvaluationCompensation(actor: WorkContext, draftId: string, raw: unknown, key: string) { return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.compensation.cancel',purpose:'settle-existing'},(database,current)=>invoke(()=>application(database, actor).cancelEvaluationCompensation(current, draftId, raw, key))); }
