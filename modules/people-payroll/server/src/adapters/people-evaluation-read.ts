import { evaluationAssessmentRow, evaluationDefinitionRow } from './pp-read-tail-r67-native';
import { requirePerformanceHistory, withPerformancePurchasedRead } from '@erpx/people-payroll-server/adapters/performance-purchases';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';

import "server-only";
import { type DefinitionKind } from "@erpx/people-payroll-ui/lib/people-evaluation";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";

import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { captureJobAuthority } from "@erpx/identity-access-server/public/iam-jobs";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { iamMutationGuards } from "@erpx/identity-access-server/public/iam-store";

import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { type Row, type AssessmentRow } from '@erpx/people-payroll-server/domain/people-evaluation';

import { peopleEvaluationWorkflowFacts } from '@erpx/workflow-server/public/people-evaluation-facts';

import{createPeopleEvaluationRead,type PeopleEvaluationReadPorts}from '@erpx/people-payroll-server/application/people-evaluation';
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
export function nativeEvaluationReadRepository(database:SqlDatabase):PeopleEvaluationReadPorts<SqlStatement>['repository']{return{stageEvaluationAuthorityEffect(...args) { return peopleEvaluationWorkflowFacts(database).stageEvaluationAuthorityEffect(...args); },readEvaluationEmployeesRows(companyId: string, userId: string, companyId2: string, companyId3: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null, role: string) {
            return nativePeoplePayrollReadAll<Row>('people_payroll_rd_evaluation_employees_rows',[companyId, userId, companyId2, companyId3, branchId, branchId2, departmentId, departmentId2, role],database);
        },readEvaluationDefinitionRow(id: string, kind: "skill" | "benchmark" | "policy" | "role" | "band" | "cycle", companyId: string, value: number[], v: number | undefined) {
            return evaluationDefinitionRow<{
                id: string;
                kind: DefinitionKind;
                version: number;
                payload_json: string;
                updated_at: number;
            }>(database, id, kind, companyId, value, v);
        },readEvaluationAssessmentRow(assessmentId: string, companyId: string) { return evaluationAssessmentRow<AssessmentRow>(database, assessmentId, companyId); }};}
function application(database?:SqlDatabase){return createPeopleEvaluationRead({repository:nativeEvaluationReadRepository(database!),ids:{newId:()=>crypto.randomUUID()},authorize:requirePermission,batch:(effects,context)=>executeWithNativeEffects(database!,effects,{db:database!, ...context}),purchasedHistory:actor=>fromNative(()=>requirePerformanceHistory(database!,actor)),captureAuthority:(...args)=>fromNative(()=>captureJobAuthority(database!,...args)),authorityGuards:(...args)=>iamMutationGuards(database!,...args)});}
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
export async function evaluationAuthority(db: SqlDatabase, actor: WorkContext, permission = "people.read") { return invoke(() => application(db).evaluationAuthority(actor, permission)); }
async function evaluationEmployees(db: SqlDatabase, actor: WorkContext) { return withPerformancePurchasedRead(actor,database=>invoke(()=>application(database).evaluationEmployees(actor)),db); }
async function evaluationEmployee(db: SqlDatabase, actor: WorkContext, engagementId: string) { return withPerformancePurchasedRead(actor,database=>invoke(()=>application(database).evaluationEmployee(actor, engagementId)),db); }
export async function evaluationDefinition(db: SqlDatabase, actor: WorkContext, id: string, kind: DefinitionKind, v?: number) { return withPerformancePurchasedRead(actor,database=>invoke(()=>application(database).evaluationDefinition(actor, id, kind, v)),db); }
export async function evaluationAssessment(db: SqlDatabase, actor: WorkContext, assessmentId: string) { return withPerformancePurchasedRead(actor,database=>invoke(()=>application(database).evaluationAssessment(actor, assessmentId)),db); }
