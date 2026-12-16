import { planIdentityStatement } from './native-control-read-plan';
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

export function pmsIdentityAccessFacts(db: SqlDatabase) {
    return {
        readAssignments: (facts: {
            companyId: string;
            fact1: number;
            fact2: number;
            fact3: string;
        }) => planIdentityStatement(db, 'pc_pms_command_recipients', [facts.companyId, facts.fact1, facts.fact2, facts.fact3]).all<{
            id: string;
            name: string;
        }>().then(r => r.results),
        readAssignments2: (facts: {
            assigneeId: unknown;
            companyId: string;
            fact2: number;
            fact3: number;
            branchId: string;
        }) => planIdentityStatement(db, 'pc_pms_assignee_scope', [facts.assigneeId, facts.companyId, facts.fact2, facts.fact3, facts.branchId]).first()
    };
}
