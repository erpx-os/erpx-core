import { nativePrepare } from '@erpx/identity-access-server/public/native-identity-write';
import {stagePayrollAdvanceNotification,stagePayrollCorrectionNotification} from "@erpx/collaboration-server/public/native/native-payroll-notification";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityControlRead, planIdentityGuard} from './native-control-read-plan';
export function payrollIdentityFacts(database: SqlDatabase, actor?: WorkContext) {
    return { stageTransitionEngagementEffect3(now: number, user_id: string, companyId: string, person_id: string) { return nativePrepare("w_owner_revoke_engagement").bind(now, user_id, companyId, person_id); },
        async stageRequestPayrollAdvanceEffect3(id:string,companyId:string,id2:string,now:number,companyId2:string,now2:number,userId:string) {if(!actor)throw new Error("PAYROLL_NOTICE_ACTOR_REQUIRED");return stagePayrollAdvanceNotification(database,actor,id,now);},
        async readPayrollAdvanceAlertTargetEffect(advanceId: string, companyId: string, userId: string, userId2: string, now: number) {
            return executeNativeFirst<string>(database, await planIdentityControlRead('pc_payroll_advance_alert_target', [advanceId, companyId, userId, userId2, now]), "id");
        },
        guard141(key: string, value: "mapping-review", mappingId: string, companyId: string, expectedVersion: number, userId: string) { return planIdentityGuard(database, companyId, key, value, 'pc_payroll_mapping_review', [mappingId, companyId, expectedVersion, userId], {userId:actor?.userId,assignmentId:actor?.assignmentId}); },
        guard155(key: string, value: "run", runId: string, companyId: string, expectedVersion: number, userId: string) { return planIdentityGuard(database, companyId, key, value, 'pc_payroll_run_review', [runId, companyId, expectedVersion, userId], {userId:actor?.userId,assignmentId:actor?.assignmentId}); },
        async stageRequestPayrollCorrectionEffect3(id:string,companyId:string,id2:string,now:number,companyId2:string,now2:number,userId:string) {if(!actor)throw new Error("PAYROLL_NOTICE_ACTOR_REQUIRED");return stagePayrollCorrectionNotification(database,actor,id,now);},
        async readPayrollCorrectionAlertTargetEffect(userId: string, correctionId: string, companyId: string, now: number) {
            return executeNativeFirst<string>(database, await planIdentityControlRead('pc_payroll_correction_alert_target', [userId, correctionId, companyId, now]), "run_id");
        },
        guard195(commandId: string, value: "batch-version", batchId: string, companyId: string, expectedVersion: number, userId: string) { return planIdentityGuard(database, companyId, commandId, value, 'pc_payroll_batch_review', [batchId, companyId, expectedVersion, userId], {userId:actor?.userId,assignmentId:actor?.assignmentId}); } };
}
