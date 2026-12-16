import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { type RecordScope } from "@erpx/operations-server/public/staff-policy";
import { policyRead, hasPolicyReadSnapshot, policyNow } from "@erpx/identity-access-server/public/iam-read-snapshot";
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';

/** Scoped workflow-role account facts retain the operation snapshot cache. */
export async function workflowStaffRoleUsers(db: SqlDatabase, scope: RecordScope, role: string | null) {
  return (await policyRead(db, JSON.stringify(["role-users", scope.company_id, scope.branch_id, scope.department_id, role]), () => readWorkflowStaffRoleUsers(db, scope, role))).slice();
}
async function readWorkflowStaffRoleUsers(
  db: SqlDatabase,
  scope: RecordScope,
  role: string | null,
) {
  if (hasPolicyReadSnapshot()) {
    const pools = await policyRead(db, JSON.stringify(["workflow-role-pools",scope.company_id,scope.branch_id,scope.department_id]), async () => {
      const now = policyNow();
      const rows = (await executeNativeAll<{user_id:string;workflow_role:string|null}>(db, await planIdentityControlRead('pc_workflow_role_pools', [scope.company_id,now,now,scope.company_id,now,now,scope.branch_id,scope.department_id,scope.branch_id,scope.branch_id,scope.department_id,scope.department_id]))).results;
      const pools = new Map<string|null,string[]>();
      for (const row of rows) { const ids = pools.get(row.workflow_role) ?? []; ids.push(row.user_id); pools.set(row.workflow_role,ids); }
      return pools;
    });
    return pools.get(role) ?? [];
  }
  const now = Date.now();
  const rows = await executeNativeAll<{ user_id: string }>(db, await planIdentityControlRead('pc_workflow_role_users', [scope.company_id, now, now, scope.company_id, role, role, now, now, scope.branch_id, scope.department_id, scope.branch_id, scope.branch_id, scope.department_id, scope.department_id]));
  return rows.results.map((row) => row.user_id);
}

