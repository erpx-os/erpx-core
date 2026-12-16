import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeFirst } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead } from "./native-control-read-plan";
export function attachmentServiceIdentityAccessFacts(db: SqlDatabase) {
    return { readActiveWorkContexts2: async (facts: {
            sessionId: string;
            companyId: string;
        }) => await executeNativeFirst<{
                assignment_id: string | null;
                assignment_version: number | null;
                revision: number;
                expires_at: number;
                user_id: string;
            }>(db, await planIdentityControlRead('pc_attachment_workspace_lock', [facts.sessionId, facts.companyId])),
        readAssignments3: async (facts: {
            assignmentId: string;
            assignmentVersion: number;
            userId: string;
            role: string;
            companyId: string;
            branchId: string | null;
            departmentId: string | null;
        }) => await executeNativeFirst<{
                id: string;
            }>(db, await planIdentityControlRead('pc_attachment_assignment_share', [facts.assignmentId, facts.assignmentVersion, facts.userId, facts.role, facts.companyId, facts.branchId, facts.departmentId])) };
}
