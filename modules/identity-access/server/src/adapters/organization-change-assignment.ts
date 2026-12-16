import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {planIdentityStatement} from "./native-control-read-plan";
export async function organizationChangeAssignmentActive(db:SqlDatabase,actor:WorkContext){
  return !!await planIdentityStatement(db,'pc_organization_change_assignment_active',[actor.assignmentId,actor.userId,actor.companyId,actor.role]).first();
}
