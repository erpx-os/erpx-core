import "server-only";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { serviceOwner } from "@erpx/support-server/public/service-access";
import { EmployeeRequestsIdentityAccessFacts } from "@erpx/identity-access-server/public/records-employee-requests-facts";
import { resourceRequestRoute } from "@erpx/people-payroll-server/public/expense-routing";
import { nativeEmployeeRequestDetailVariant } from '@erpx/records-server/public/native-employee-requests';
import { createRequestAdministrationQuery } from "@erpx/records-server/application/request-administration";

type AdminRequestRow = {id:string;state:string;kind:string;requester_user_id:string;created_by:string};
type AdminDetail = {request:AdminRequestRow;blockedReason:string|null};

export function requestAdministrationData(actor: WorkContext, record?: string, cookie: string | null = null) {
  let db: SqlDatabase;
  const detail = async (id: string) => nativeEmployeeRequestDetailVariant(actor, id, cookie, { includeEvidence: false });
  return createRequestAdministrationQuery({
    prepare: async () => { db = (await holdingResources(actor.holdingId)).write; },
    owner: () => serviceOwner(db, actor),
    list: async () => {
      const owner = await serviceOwner(db, actor);
      const rows = (await EmployeeRequestsIdentityAccessFacts(db).readListEmployeeRequestsRows(actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId, owner ? 1 : 0, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId)).results;
      const visible: AdminRequestRow[] = [];
      for (const row of rows) {
        try {
          visible.push((await detail(row.id)).request as unknown as AdminRequestRow);
        }
        catch (error) {
          if (error instanceof ApiError && error.status === 404) continue;
          throw error;
        }
      }
      return visible;
    },
    detail: async id => (await detail(id)) as unknown as AdminDetail,
    route: request => resourceRequestRoute(db, actor.companyId, request.requester_user_id, request.created_by),
  })(record);
}
