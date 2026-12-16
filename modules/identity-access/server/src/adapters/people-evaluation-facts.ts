import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeFirst } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead } from "./native-control-read-plan";
export function peopleEvaluationIdentityAccessFacts(database: SqlDatabase) {
    return { async readTransitionEvaluationAssessmentEffect(userId: string, created_by: string, companyId: string) { return executeNativeFirst<boolean>(database, await planIdentityControlRead('pc_same_person_probe', [userId, created_by, companyId]), "same"); },
        async readTransitionEvaluationAssessmentEffect2(userId: string, reviewed_by: string, companyId: string) { return executeNativeFirst<boolean>(database, await planIdentityControlRead('pc_same_person_probe', [userId, reviewed_by, companyId]), "same"); },
        async readApproveEvaluationCompensationEffect(userId: string, created_by: unknown, companyId: string) { return executeNativeFirst<boolean>(database, await planIdentityControlRead('pc_same_person_probe', [userId, created_by as string, companyId]), "same"); } };
}
