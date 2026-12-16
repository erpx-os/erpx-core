import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import { planIdentityStatement } from './native-control-read-plan';
export async function executiveCurrentAuthoritySource(db:SqlDatabase,a:WorkContext,now:number) {
  const iam=a.iam;
  const valid=await planIdentityStatement(db, 'pc_executive_current_authority', [a.assignmentId,a.companyId,a.userId,a.role,a.branchId,a.departmentId,now,now,
      a.authority?.assignmentVersion??iam?.queuedAssignmentVersion??null,a.authority?.assignmentVersion??iam?.queuedAssignmentVersion??null,now,now,
      iam?.roleRevision??null,iam?.roleRevision??null,iam?.identityVersion??null,iam?.identityVersion??null,
      iam?.emergencyUntil??null,iam?.emergencyUntil??null,now,a.authority?.sessionId??null,
      a.authority?.sessionId??null,a.authority?.sessionId??null,a.authority?.revision??null,now]).first();
  return !!valid;
}
