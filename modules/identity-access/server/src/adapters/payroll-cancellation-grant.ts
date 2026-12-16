import 'server-only';import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';import type {WorkContext} from '@erpx/identity-access-server/public/authorization';import { planIdentityStatement } from "./native-control-read-plan";
export async function payrollCancellationGrant(db: SqlDatabase, actor: WorkContext) {
  const grant = await planIdentityStatement(db, "pc_payroll_cancellation_grant", [actor.assignmentId, actor.companyId, actor.userId, actor.role]).first();
  return !!grant;
}

