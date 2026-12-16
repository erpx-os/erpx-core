import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {planIdentityStatement} from "./native-control-read-plan";
export function peopleDirectoryAssignmentFacts(database: SqlDatabase) {
    return { readDirectoryFacts1(assignmentId: string, userId: string, role: string, companyId: string, assignmentScope: WorkContext["assignmentScope"], now: number, now2: number) {
            return planIdentityStatement(database,'pc_directory_assignment_facts',[assignmentId, userId, role, companyId, assignmentScope, now, now2]).first();
        } };
}
