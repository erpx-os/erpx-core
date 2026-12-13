import {PP_LOCK_ENGAGEMENT_ROW, PP_LOCK_LEAVE_POLICY_ASSIGNMENT_ROW, PP_LOCK_LEAVE_REQUEST_OWNED_ROW, ppLockFirst} from './pp-lock-tail-r68-native';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import { nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {withWorkforcePurchasedRead,withWorkforcePurchasedCommand,withWorkforceAccrualTransaction} from "@erpx/people-payroll-server/adapters/workforce-purchases";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { activeStaff, requireCompanyAuthority } from "@erpx/operations-server/public/staff-policy";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { replayCommand } from "@erpx/workflow-server/public/commands";
import {nativePpCommit} from '@erpx/people-payroll-server/adapters/native-people-payroll-commit';
import {openApproval} from '@erpx/workflow-server/public/approval-planning';
import { leaveCreateSchema, leavePreviewSchema } from "@erpx/people-payroll-ui/lib/leave-self-service";
import { leaveListPageSchema } from "@erpx/people-payroll-server/domain/leave-self-service";
import { nativeLeavePage, nativeLeaveSummary } from "./native-leave-summary";
import { z } from "zod";
import {peopleRequestRoute} from '@erpx/organization-server/public/department-authority-reads';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import { availableLeaveEvidence } from "@erpx/people-payroll-server/public/leave-evidence";
import { isTransactionalSqlDatabase, type SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { type Policy, type LeaveType, leaveListFilterSchema, type LeaveListRow, leaveEditSchema, leaveAdminSchema } from '@erpx/people-payroll-server/domain/leave-self-service';
import { createLeaveSelfServiceApplication, type LeaveSelfServicePorts, type LeaveSelfServiceRepository } from '@erpx/people-payroll-server/application/leave-self-service';
import { leaveEmployeeFacts } from '@erpx/operations-server/public/leave-self-service-facts';
export { leaveAdminSchema, leaveEditSchema, leaveListFilterSchema, type LeaveCalendarMonth } from '@erpx/people-payroll-server/domain/leave-self-service';
function serviceContext(provided?: SqlDatabase,providedOwned=false): LeaveSelfServicePorts<SqlStatement> {
    let database = provided!;
    const r: LeaveSelfServiceRepository<SqlStatement> = { readPolicyForMatches(companyId: string, engagement_id: string, date: string, date2: string, date3: string, date4: string) {
            return nativePeoplePayrollReadAll<Policy>('people_payroll_rd_leave_report_1',[companyId, engagement_id, date, date2, date3, date4],database).then(result => result.results);
        },
        readBalanceEffect(companyId: string, engagementId: string, leaveTypeId: string, year: number) {
            return nativePeoplePayrollReadAll<{ available: number; reserved: number; used: number; accrued: number }>('people_payroll_rd_leave_balance_effect',[companyId,engagementId,leaveTypeId,year],database).then(result=>result.results[0]);
        },
        readPreviewLeaveType(policy_version_id: string, leaveTypeId: string, companyId: string, startDate: string, endDate: string) { return nativePeoplePayrollReadAll<LeaveType>('people_payroll_rd_leave_preview_type',[policy_version_id,leaveTypeId,companyId,startDate,endDate],database).then(result=>result.results[0]);
        },
        readPreviewLeaveHolidays(holiday_calendar_id: string, startDate: string, endDate: string) {
            return nativePeoplePayrollReadAll<{
                holiday_date: string;
            }>('people_payroll_rd_leave_report_2',[holiday_calendar_id, startDate, endDate],database).then(result => result.results);
        },
        readPreviewLeavePublished(companyId: string, department_id: string | null, endDate: string, startDate: string) {
            return nativePeoplePayrollReadAll<{
                week_start: string;
            }>('people_payroll_rd_leave_report_3',[companyId, department_id, endDate, startDate],database).then(result => result.results);
        },
        readPreviewLeaveRosterDates(companyId: string, engagement_id: string, startDate: string, endDate: string) {
            return nativePeoplePayrollReadAll<{
                local_date: string;
            }>('people_payroll_rd_leave_report_4',[companyId, engagement_id, startDate, endDate],database).then(result => result.results);
        },
        readPreviewLeaveCandidates(companyId: string, engagement_id: string, excludeId: string | null, startDate: string, endDate: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                number: string;
                state: string;
                leave_date: string;
                segment: string;
            }>('people_payroll_rd_leave_report_5',[companyId, engagement_id, excludeId, startDate, endDate],database).then(result => result.results);
        },
        readPreviewLeaveLegacy(companyId: string, engagement_id: string, excludeId: string | null, endDate: string, startDate: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                number: string;
                state: string;
            }>('people_payroll_rd_leave_report_6',[companyId, engagement_id, excludeId, endDate, startDate],database).then(result => result.results);
        },
        readPreviewLeaveApprovers(companyId: string, value: string) {
            return nativePeoplePayrollReadAll<{
                user_id: string;
                legal_name: string;
            }>('people_payroll_rd_leave_report_7',[companyId, value],database).then(result => result.results);
        },
        readSaveSelfServiceLeaveEffect(engagement_id: string) { return ppLockFirst(PP_LOCK_ENGAGEMENT_ROW, [engagement_id], database); },
        readSaveSelfServiceLeaveRow(id: string, companyId: string, userId: string) {
            return ppLockFirst<{
                version: number;
                state: string;
                engagement_id: string;
            }>(PP_LOCK_LEAVE_REQUEST_OWNED_ROW, [id, companyId, userId], database, companyId);
        },
        readSaveSelfServiceLeaveEmployee(...args) { return leaveEmployeeFacts(database).readSaveSelfServiceLeaveEmployee(...args); },
        stageSaveSelfServiceLeaveEffect(...args) { return leaveEmployeeFacts(database).stageSaveSelfServiceLeaveEffect(...args); },
        stageSaveSelfServiceLeaveEffect2(id: string, value: string, employeeId: string, person_id: string, engagement_id: string, companyId: string, value2: string, department_id: string | null, startDate: string, value3: number, handoverNote: string, userId: string, now: number, now2: number) { return nativePpStatement('leave_ss_stmt_1').bind(id, value, employeeId, person_id, engagement_id, companyId, value2, department_id, startDate, value3, handoverNote, userId, now, now2); },
        stageSaveSelfServiceLeaveEffect3(startDate: string, value: number, handoverNote: string, leaveTypeId: string, endDate: string, startSegment: "full" | "first_half" | "second_half", endSegment: "full" | "first_half" | "second_half", id: string, units: number, value2: string, value3: string, evidenceDueAt: number | null, state: "draft" | "pending_approval", now: number, state2: "draft" | "pending_approval", version: number, userId: string, key: string, now2: number, id2: string) {
            return nativePpStatement('leave_ss_stmt_2').bind(startDate, value, handoverNote, leaveTypeId, endDate, startSegment, endSegment, id, units, value2, value3, evidenceDueAt, state, now, state2, version, userId, key, now2, id2);
        },
        stageSaveSelfServiceLeaveEffect4(id: string) { return nativePpStatement('leave_ss_stmt_3').bind(id); },
        stageSaveSelfServiceLeaveEffect5(value: string, id: string, companyId: string, date: string, segment: "full" | "first_half" | "second_half", units: number, source: "roster" | "workweek") { return nativePpStatement('leave_ss_stmt_4').bind(value, id, companyId, date, segment, units, source); },
        stageSaveSelfServiceLeaveEffect6(value: string, companyId: string, engagement_id: string, leaveTypeId: string, id: string, value2: number, value3: string, year: number, value4: string, value5: "Pending leave reservation", userId: string, now: number) { return nativePpStatement('leave_ss_stmt_5').bind(value, companyId, engagement_id, leaveTypeId, id, value2, value3, year, value4, value5, userId, now); },
        readNormalizeLegacyLeaveExisting(recordId: string, companyId: string, userId: string) {
            return nativePeoplePayrollReadAll<{ leave_type_id: string; end_date: string; start_segment: 'full' | 'first_half' | 'second_half'; end_segment: 'full' | 'first_half' | 'second_half' }>('people_payroll_rd_leave_normalize_legacy',[recordId,companyId,userId],database).then(result=>result.results[0]);
        },
        async readAdministerLeaveEffect(leaveTypeId: string, companyId: string) { return (await nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_leave_type_id_company_exists', [leaveTypeId, companyId], database)).results[0] ?? null; },
        async readAdministerLeaveEffect2(engagementId: string, companyId: string) { return (await nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_hr_engagement_id_company_exists', [engagementId, companyId], database)).results[0] ?? null; },
        async readAdministerLeaveEffect3(leaveTypeId: string, companyId: string) { return (await nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_leave_type_id_company_exists', [leaveTypeId, companyId], database)).results[0] ?? null; },
        readAdministerLeaveEffect4(calendarId: string, companyId: string) { return nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_leave_calendar_exists',[calendarId,companyId],database).then(result=>result.results[0]); },
        async readAdministerLeaveEffect5(engagementId: string, companyId: string) { return (await nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_hr_engagement_id_company_exists', [engagementId, companyId], database)).results[0] ?? null; },
        stageAdministerLeaveEffect(id: string, companyId: string, code: string, name: string, description: string, tracked: boolean, evidenceAfterUnits: number | null, evidenceNote: string, value: string, userId: string, now: number, now2: number) {
            return nativePpStatement('leave_ss_stmt_6')
                .bind(id, companyId, code, name, description, tracked, evidenceAfterUnits, evidenceNote, value, userId, now, now2);
        },
        stageAdministerLeaveEffect2(id: string, companyId: string, name: string, timezone: string, userId: string, now: number) { return nativePpStatement('leave_ss_stmt_7').bind(id, companyId, name, timezone, userId, now); },
        stageAdministerLeaveEffect3(id: string, companyId: string, policyKey: string, version: number, name: string, effectiveFrom: string, effectiveTo: string | null, timezone: string, value: string, allowNegative: boolean, userId: string, now: number) { return nativePpStatement('leave_ss_stmt_8').bind(id, companyId, policyKey, version, name, effectiveFrom, effectiveTo, timezone, value, allowNegative, userId, now); },
        stageAdministerLeaveEffect4(id: string, leaveTypeId: string, grantKind: "annual" | "period" | "accrual" | "untracked", grantUnits: number, accrualUnits: number, accrualPeriod: "annual" | "monthly" | "quarterly" | null, carryoverLimit: number | null, employeeEligible: boolean, contractorEligible: boolean, evidenceMinUnits: number | null, evidencePurpose: "medical_certificate" | "leave_supporting_photo" | null, evidenceMinCount: number, evidenceDueStage: "before_submit" | "before_final_approval", evidenceGraceDays: number, evidenceNote: string, leaveTypeId2: string, companyId: string) {
            return nativePpStatement('leave_ss_stmt_9').bind(id, leaveTypeId, grantKind, grantUnits, accrualUnits, accrualPeriod, carryoverLimit, employeeEligible, contractorEligible, evidenceMinUnits, evidencePurpose, evidenceMinCount, evidenceDueStage, evidenceGraceDays, evidenceNote, leaveTypeId2, companyId);
        },
        stageAdministerLeaveEffect5(id: string, calendarId: string, date: string, name: string, calendarId2: string, companyId: string) { return nativePpStatement('leave_ss_stmt_10').bind(id, calendarId, date, name, calendarId2, companyId); },
        readAdministerLeaveOverlaps(companyId: string, engagementId: string, value: string, effectiveFrom: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                policy_key: string;
                effective_from: string;
            }>('people_payroll_rd_leave_report_8',[companyId, engagementId, value, effectiveFrom],database).then(result => result.results);
        },
        stageAdministerLeaveEffect6(value: string, id: string) { return nativePpStatement('leave_ss_stmt_11').bind(value, id); },
        readAdministerLeaveEffect6(policyVersionId: string, companyId: string) { return nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_leave_policy_version_row',[policyVersionId,companyId],database).then(result=>result.results[0]); },
        stageAdministerLeaveEffect7(id: string, companyId: string, engagementId: string, policyVersionId: string, calendarId: string | null, effectiveFrom: string, effectiveTo: string | null, userId: string, now: number, engagementId2: string, companyId2: string) { return nativePpStatement('leave_ss_stmt_12').bind(id, companyId, engagementId, policyVersionId, calendarId, effectiveFrom, effectiveTo, userId, now, engagementId2, companyId2); },
        readAdministerLeaveRow(id: string, companyId: string) {
            return ppLockFirst<{
                effective_from: string;
                version: number;
            }>(PP_LOCK_LEAVE_POLICY_ASSIGNMENT_ROW, [id, companyId], database, companyId);
        },
        stageAdministerLeaveEffect8(effectiveTo: string, id: string, companyId: string) { return nativePpStatement('leave_ss_stmt_13').bind(effectiveTo, id, companyId); },
        stageAdministerLeaveEffect9(id: string, companyId: string, engagementId: string, leaveTypeId: string, units: number, effectiveDate: string, key: string, note: string, userId: string, now: number) { return nativePpStatement('leave_ss_stmt_14').bind(id, companyId, engagementId, leaveTypeId, units, effectiveDate, key, note, userId, now); },
        readRunLeaveAccrualsDue(effectiveDate: string, effectiveDate2: string, effectiveDate3: string, effectiveDate4: string, effectiveDate5: string, value: string | null, value2: string | null) {
            return nativePeoplePayrollReadAll<{
                company_id: string;
                engagement_id: string;
                leave_type_id: string;
                assignment_id: string;
                policy_version_id: string;
                grant_kind: string;
                grant_units: number;
                accrual_units: number;
                accrual_period: string | null;
                carryover_limit: number | null;
                first_day: string;
                last_day: string;
            }>('people_payroll_rd_leave_report_9',[effectiveDate, effectiveDate2, effectiveDate3, effectiveDate4, effectiveDate5, value, value2],database).then(result => result.results);
        },
        stageRunLeaveAccrualsResult(value: string, company_id: string, engagement_id: string, leave_type_id: string, kind: string, units: number, date: string, value2: string, value3: string, now: number, value4: string[]) {
            return nativePpStatement('leave_ss_stmt_15')
                .bind(value, company_id, engagement_id, leave_type_id, kind, units, date, value2, value3, now, value4[0] ?? null).run();
        },
        readLeaveAdministrationTypespoliciescalendarsengagementsassignmentseligibilities(companyId: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                name: string;
                tracked: boolean;
            }>('people_payroll_rd_leave_report_10',[companyId],database).then(result => result.results);
        },
        readLeaveAdministrationTypespoliciescalendarsengagementsassignmentseligibilities2(companyId: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                name: string;
                version: number;
                effective_from: string;
                effective_to: string | null;
            }>('people_payroll_rd_leave_report_11',[companyId],database).then(result => result.results);
        },
        readLeaveAdministrationTypespoliciescalendarsengagementsassignmentseligibilities3(companyId: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                name: string;
            }>('people_payroll_rd_leave_report_12',[companyId],database).then(result => result.results);
        },
        readLeaveAdministrationTypespoliciescalendarsengagementsassignmentseligibilities4(companyId: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                name: string;
                worker_type: string;
            }>('people_payroll_rd_leave_report_13',[companyId],database).then(result => result.results);
        },
        readLeaveAdministrationTypespoliciescalendarsengagementsassignmentseligibilities5(companyId: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
                name: string;
                policy: string;
                effective_from: string;
                effective_to: string | null;
                version: number;
            }>('people_payroll_rd_leave_report_14',[companyId],database).then(result => result.results);
        },
        readLeaveAdministrationTypespoliciescalendarsengagementsassignmentseligibilities6(companyId: string) {
            return nativePeoplePayrollReadAll<{
                engagement_id: string;
                eligible: boolean;
                version: number;
                top_level: boolean;
            }>('people_payroll_rd_leave_report_15',[companyId],database).then(result => result.results);
        } };
    return { repository: r, clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, prepare: async (holding) => {
            if (!provided)
                database = (await holdingResources(holding)).write;
        }, commands: { replay: (...args) => replayCommand(database, ...args), commit: (...args) => nativePpCommit(database, ...args) }, production: process.env.NODE_ENV === 'production', batch: effects => database.batch(effects), decode: value => Buffer.from(value, 'base64url').toString('utf8'), encode: value => Buffer.from(value).toString('base64url'), activeStaff: (...args) => fromNative(() => activeStaff(database, ...args)), requireCompanyAuthority: (...args) => fromNative(() => requireCompanyAuthority(database, ...args)), openApproval: (...args) => fromNative(() => openApproval(database, ...args)), peopleRequestRoute: (...args) => fromNative(() => peopleRequestRoute(database, ...args)), availableLeaveEvidence: (...args) => fromNative(() => availableLeaveEvidence(database, ...args)), transaction: run => {
            if(providedOwned)return run(serviceContext(database,true));
            if (!isTransactionalSqlDatabase(database))
                throw new Error('LEAVE_TRANSACTION_REQUIRED');
            return database.transaction(tx => run(serviceContext(tx)));
        } };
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
export async function previewLeave(context: WorkContext, raw: z.infer<typeof leavePreviewSchema>, excludeId: string | null = null, database?: SqlDatabase) { return withWorkforcePurchasedRead(context,tx=>invoke(() => createLeaveSelfServiceApplication(serviceContext(tx)).previewLeave(context,raw,excludeId)),database); }
export async function leaveSummary(context: WorkContext) { return invoke(() => nativeLeaveSummary(context)); }
export async function listOwnLeavePage(context: WorkContext, raw: {
    filter?: string;
    limit?: number | string;
    cursor?: string;
}) { const input = leaveListPageSchema.parse(raw), page = await nativeLeavePage(context, input); return { items: page.items as LeaveListRow[], hasMore: page.hasMore, nextCursor: page.nextCursor }; }

export async function createSelfServiceLeave(context: WorkContext, raw: z.infer<typeof leaveCreateSchema>, key: string) { return withWorkforcePurchasedCommand(context,{key,operation:"leave.self.create",purpose:"new-work",resultKind:"leave"},tx=>invoke(() => createLeaveSelfServiceApplication(serviceContext(tx,Boolean(tx))).createSelfServiceLeave(context,raw,key))); }
export async function editSelfServiceLeave(context: WorkContext, id: string, raw: z.infer<typeof leaveEditSchema>, key: string) { return withWorkforcePurchasedCommand(context,{key,operation:raw.saveOnly?"leave.self.save":"leave.self.submit",purpose:"new-work",target:{kind:"leave",id}},tx=>invoke(() => createLeaveSelfServiceApplication(serviceContext(tx,Boolean(tx))).editSelfServiceLeave(context,id,raw,key))); }
export async function normalizeLegacyLeave(context: WorkContext, input: {
    startDate: string;
    days: number;
    handoverNote: string;
}, recordId?: string) { const summary = await nativeLeaveSummary(context), { write } = await holdingResources(context.holdingId); return invoke(() => createLeaveSelfServiceApplication(serviceContext(write)).normalizeLegacyLeave(context, input, recordId, summary)); }
export async function listOwnLeave(context: WorkContext, state?: string) { const summary = await nativeLeaveSummary(context), { write } = await holdingResources(context.holdingId); return invoke(() => createLeaveSelfServiceApplication(serviceContext(write)).listOwnLeave(context, state, summary)); }
export async function administerLeave(context: WorkContext, raw: z.infer<typeof leaveAdminSchema>, key: string) { return withWorkforcePurchasedCommand(context,{key,operation:"leave.policy.manage",purpose:raw.resource==="assignment_end"?"settle-existing":"new-work",permission:"leave.policy.manage",target:{kind:"configuration",id:context.companyId}},tx=>invoke(() => createLeaveSelfServiceApplication(serviceContext(tx,Boolean(tx))).administerLeave(context,raw,key))); }
export async function runLeaveAccruals(db: SqlDatabase, effectiveDate: string, companyId?: string) { if(await peoplePackageEnforcementMode()==="disabled")return invoke(()=>createLeaveSelfServiceApplication(serviceContext(db)).runLeaveAccruals(effectiveDate,companyId));return withWorkforceAccrualTransaction(db,async(tx,permits)=>{const companies=companyId?[{company_id:companyId}]:(await nativePeoplePayrollReadAll<{company_id:string}>('people_payroll_rd_leave_accrual_companies',[],tx)).results;let inserted=0;for(const company of companies)if(await permits(company.company_id))inserted+=await invoke(()=>createLeaveSelfServiceApplication(serviceContext(tx,true)).runLeaveAccruals(effectiveDate,company.company_id));return inserted;}); }
export async function leaveAdministration(context: WorkContext) { return withWorkforcePurchasedRead(context,tx=>invoke(() => createLeaveSelfServiceApplication(serviceContext(tx)).leaveAdministration(context))); }
