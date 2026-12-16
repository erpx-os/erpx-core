import {PP_LOCK_OVERTIME_ENGAGEMENT_ROW, PP_LOCK_OVERTIME_REQUEST_ROW, ppLockFirst} from './pp-lock-tail-r68-native';
import {
    overtimeEligibility,
    overtimeOverlap,
    overtimePreviewTime,
    overtimeRecord,
    overtimeReviewer,
    overtimeRosterShiftEffect,
    overtimeTimeConflict,
} from './pp-read-tail-r26-native';
import { nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import{nativeOvertimeReadRepository}from '@erpx/people-payroll-server/adapters/overtime-read';
import type{getOvertime}from '@erpx/people-payroll-server/public/overtime-read';
import {workforcePurchaseControls,withWorkforcePurchasedRead,withWorkforcePurchasedCommand} from "@erpx/people-payroll-server/adapters/workforce-purchases";
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { activeStaff, requireCompanyAuthority } from "@erpx/operations-server/public/staff-policy";
import {peopleRequestRoute} from '@erpx/organization-server/public/department-authority-reads';
import {approvalView,openApproval,prepareDecision,closeApprovals} from '@erpx/workflow-server/public/approval-planning';
import { replayCommand } from "@erpx/workflow-server/public/commands";
import {nativePpCommit} from '@erpx/people-payroll-server/adapters/native-people-payroll-commit';
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { overtimeCommandSchema, type OvertimeDetails } from "@erpx/people-payroll-ui/lib/overtime";
import { prepareAttachmentBinding } from "@erpx/files-server/public/attachments/service";
import { isTransactionalSqlDatabase, type SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeOvertimeNotification } from './native-overtime-notification';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { overtimeEvidenceFacts } from '@erpx/files-server/public/overtime-evidence-facts';

import { type OvertimeRow } from '@erpx/people-payroll-server/domain/overtime';
import { createOvertimeApplication, type OvertimeRepository, type OvertimePorts } from '@erpx/people-payroll-server/application/overtime';
export type { OvertimeRow } from '@erpx/people-payroll-server/domain/overtime';
export type OvertimeDetail=Awaited<ReturnType<typeof getOvertime>>;
function serviceContext(actor: WorkContext, provided?: SqlDatabase,providedOwned=false): OvertimePorts<SqlStatement> {
    let database = provided!;
    const repository: OvertimeRepository<SqlStatement> = { readOvertimeSetupEligibility(companyId: string, engagement_id: string) {
            return overtimeEligibility<{
                eligible: boolean;
            }>(database, companyId, engagement_id).then(result => result.results[0] ?? null);
        },
        readPreviewOvertimeTime(startLocal: string, timezone: string, endLocal: string, timezone2: string, startLocal2: string, timezone3: string, timezone4: string, endLocal2: string, timezone5: string, timezone6: string) {
            return overtimePreviewTime<{
                starts_at: number;
                ends_at: number;
                local_start: string;
                local_end: string;
            }>(database, startLocal, timezone, endLocal, timezone2, startLocal2, timezone3, timezone4, endLocal2, timezone5, timezone6).then(result => result.results[0] ?? null);
        },
        readPreviewOvertimeOverlap(companyId: string, engagement_id: string, excludeId: string | null, ends_at: number, starts_at: number) { return overtimeOverlap<Record<string, unknown>>(database, companyId, engagement_id, excludeId, ends_at, starts_at).then(result => result.results[0] ?? null); },
        readPreviewOvertimeEffect(rosterShiftId: string, companyId: string, engagement_id: string) { return overtimeRosterShiftEffect<Record<string, unknown>>(database, rosterShiftId, companyId, engagement_id).then(result => result.results[0] ?? null); },
        readPreviewOvertimeReviewers(companyId: string, userId: string) {
            return overtimeReviewer<{
                legal_name: string;
            }>(database, companyId, userId).then(result => result.results[0] ?? null);
        },
        readGetOvertimeRow(...args){return nativeOvertimeReadRepository(database).readGetOvertimeRow(...args);},
        readGetOvertimeHandoff(...args){return nativeOvertimeReadRepository(database).readGetOvertimeHandoff(...args);},
        readListOvertimeRows(companyId: string, userId: string, userId2: string, assignmentId: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
            }>('people_payroll_rd_overtime_list', [companyId, userId, userId2, assignmentId], database);
        },
        stageCreateOvertimeEffect(id: string, companyId: string, engagement_id: string, person_id: string, branch_id: string | null, department_id: string | null, userId: string, mode: "advance" | "retrospective", timezone: string, startLocal: string, endLocal: string, startsAt: number, endsAt: number, breakMinutes: number, minutes: number, reason: string, lateExplanation: string, rosterShiftId: string | null, now: number, now2: number) { return nativePpStatement('pp_overtime_stmt_1').bind(id, companyId, engagement_id, person_id, branch_id, department_id, userId, mode, timezone, startLocal, endLocal, startsAt, endsAt, breakMinutes, minutes, reason, lateExplanation, rosterShiftId, now, now2); },
        readCommandOvertimeEffect(id: string, companyId: string) { return ppLockFirst(PP_LOCK_OVERTIME_REQUEST_ROW, [id, companyId], database, companyId); },
        readCommandOvertimeRecord(id: string, companyId: string) { return overtimeRecord<OvertimeRow>(database, id, companyId).then(result => result.results[0] ?? null); },
        readCommandOvertimeSets(...args) { return overtimeEvidenceFacts(database).readCommandOvertimeSets(...args); },
        stageCommandOvertimeEffect(startLocal: string, endLocal: string, timezone: string, startsAt: number, endsAt: number, breakMinutes: number, minutes: number, reason: string, lateExplanation: string, rosterShiftId: string | null, id: string) { return nativePpStatement('pp_overtime_stmt_2').bind(startLocal, endLocal, timezone, startsAt, endsAt, breakMinutes, minutes, reason, lateExplanation, rosterShiftId, id); },
        stageCommandOvertimeEffect2(value: string, id: string, authorization: boolean) { return nativePpStatement('pp_overtime_stmt_3').bind(value, id, authorization); },
        readCommandOvertimeConflict(companyId: string, engagement_id: string, value: string, value2: string) { return overtimeTimeConflict<Record<string, unknown>>(database, companyId, engagement_id, value, value2).then(result => result.results[0] ?? null); },
        stageCommandOvertimeEffect3(value: string, id: string, companyId: string, engagement_id: string, version: number, value2: string, minutes: number, timezone: string, userId: string, now: number) { return nativePpStatement('pp_overtime_stmt_4').bind(value, id, companyId, engagement_id, version, value2, minutes, timezone, userId, now); },
        stageCommandOvertimeEffect4(note: string, id: string) { return nativePpStatement('pp_overtime_stmt_5').bind(note, id); },
        stageCommandOvertimeEffect5(state: string, version: number, now: number, id: string) { return nativePpStatement('pp_overtime_stmt_6').bind(state, version, now, id); },
        readSetOvertimeEligibilityEffect(engagementId: string, companyId: string) { return ppLockFirst(PP_LOCK_OVERTIME_ENGAGEMENT_ROW, [engagementId, companyId], database, companyId); },
        readSetOvertimeEligibilityCurrent(companyId: string, engagementId: string) {
            return nativePeoplePayrollReadAll<{
                version: number;
            }>('people_payroll_rd_overtime_eligibility_version', [companyId, engagementId], database).then(result => result.results[0] ?? null);
        },
        stageSetOvertimeEligibilityEffect(topLevel: boolean, engagementId: string, companyId: string) { return nativePpStatement('pp_overtime_stmt_7').bind(topLevel, engagementId, companyId); },
        stageSetOvertimeEligibilityEffect2(companyId: string, engagementId: string, eligible: boolean, reason: string, userId: string, now: number, version: number) { return nativePpStatement('pp_overtime_stmt_8').bind(companyId, engagementId, eligible, reason, userId, now, version); } };
    return { repository, clock: { now: Date.now }, prepare: async (holding) => {
            if (!provided)
                database = (await holdingResources(holding)).write;
        }, commands: { replay: (...args) => replayCommand(database, ...args), commit: (...args) => nativePpCommit(database, ...args) }, activeStaff: (...args) => fromNative(() => activeStaff(database, ...args)), notification: (...args) => nativeOvertimeNotification(database, actor, ...args), requireCompanyAuthority: (...args) => fromNative(() => requireCompanyAuthority(database, ...args)), peopleRequestRoute: (...args) => fromNative(() => peopleRequestRoute(database, ...args)), approvalView: (...args) => fromNative(() => approvalView(database, ...args)), openApproval: (...args) => fromNative(() => openApproval(database, ...args)), prepareDecision: (...args) => fromNative(() => prepareDecision(database, ...args)), closeApprovals: (...args) => closeApprovals(database, ...args), prepareAttachmentBinding: (...args) => fromNative(() => prepareAttachmentBinding(database, ...args)), transaction: run => {
            if(providedOwned)return run(serviceContext(actor,database,true));
            if (!isTransactionalSqlDatabase(database))
                throw new Error('OVERTIME_TRANSACTION_REQUIRED');
            return database.transaction(tx => run(serviceContext(actor,tx)));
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
export async function overtimeSetup(db: SqlDatabase, actor: WorkContext) { return withWorkforcePurchasedRead(actor,tx=>invoke(() => createOvertimeApplication(serviceContext(actor,tx)).overtimeSetup(actor)),db); }
export async function previewOvertime(actor: WorkContext, raw: OvertimeDetails, actual = false, excludeId: string | null = null, database?: SqlDatabase) { return withWorkforcePurchasedRead(actor,tx=>invoke(() => createOvertimeApplication(serviceContext(actor,tx)).previewOvertime(actor,raw,actual,excludeId)),database); }

export async function listOvertime(actor: WorkContext) { return withWorkforcePurchasedRead(actor,tx=>invoke(() => createOvertimeApplication(serviceContext(actor,tx)).listOvertime(actor))); }
export async function createOvertime(actor: WorkContext, raw: OvertimeDetails, key: string) { return withWorkforcePurchasedCommand(actor,{key,operation:"overtime.create",purpose:"new-work",resultKind:"overtime"},tx=>invoke(() => createOvertimeApplication(serviceContext(actor,tx,Boolean(tx))).createOvertime(actor,raw,key))); }
export async function commandOvertime(actor: WorkContext, id: string, raw: z.infer<typeof overtimeCommandSchema>, key: string) { return withWorkforcePurchasedCommand(actor,{key,operation:`overtime.${raw.action}`,purpose:["save","submit"].includes(raw.action)?"new-work":"settle-existing",target:{kind:"overtime",id}},tx=>invoke(() => createOvertimeApplication(serviceContext(actor,tx,Boolean(tx))).commandOvertime(actor,id,raw,key))); }
export async function overtimeWork(actor: WorkContext) { return withWorkforcePurchasedRead(actor,async tx=>{const rows=await invoke(() => createOvertimeApplication(serviceContext(actor,tx)).overtimeWork(actor)),purchase=await workforcePurchaseControls(actor,tx);return !purchase?rows:rows.map(row=>((["draft","rejected"].includes(row.status)?purchase.newWork:purchase.settleExisting)?row:({...row,canAct:false,queue:row.queue==="completed"?"completed" as const:"waiting" as const})));}); }
export async function setOvertimeEligibility(actor: WorkContext, raw: unknown, key: string) { return withWorkforcePurchasedCommand(actor,{key,operation:"overtime.eligibility",purpose:"new-work",permission:"leave.policy.manage",target:{kind:"configuration",id:actor.companyId}},tx=>invoke(() => createOvertimeApplication(serviceContext(actor,tx,Boolean(tx))).setOvertimeEligibility(actor,raw,key))); }
