import {operationsPolicyVersionGuard} from "@erpx/operations-server/public/identity-policy-version-guard";
import {identitySnapshotSources as peoplepayrollSnapshotSources} from '@erpx/people-payroll-server/public/identity-snapshot-sources';
const peoplepayrollSources=peoplepayrollSnapshotSources();
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeAll } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead, planIdentityGuard } from "./native-control-read-plan";
import { type Row } from '@erpx/operations-server/public/operations-exceptions-contract';
export function OperationsExceptionsIdentityAccessFacts(database: SqlDatabase) {
    return { guard1(key: string, value: string, company_id: string, userId: string, permission: string, branch_id: string | null, department_id: string | null) {
            return planIdentityGuard(database, company_id, key, value, 'pc_operations_exceptions_guard', [company_id, userId, permission, branch_id, department_id]);
        },
        guard3(key: string, value: "policy-review", recordId: string, companyId: string, expectedVersion: number, value2: "published" | "draft", value3: string[]) { return operationsPolicyVersionGuard(database,key,value,recordId,companyId,expectedVersion,value2,value3); },
        guard4(key: string, value: "review-authority", assignmentId: string, companyId: string, userId: string) { return planIdentityGuard(database, companyId, key, value, 'pc_operations_review_authority_guard', [assignmentId, companyId, userId], {userId, assignmentId}); },
        readOperationsWorkspaceCandidatespoliciespeople3: async (companyId: string, now: number, now2: number) => await executeNativeAll<Row>(database, await planIdentityControlRead('pc_operations_workspace_candidates', [companyId, now, now2]))
    };
}
