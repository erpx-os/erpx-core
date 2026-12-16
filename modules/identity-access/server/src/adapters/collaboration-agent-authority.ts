import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';import type {StaffActor} from '@erpx/operations-server/public/staff-policy';import {planIdentityGuard} from './native-control-read-plan';export function socialAgentAssignmentGuard(db:SqlDatabase,key:string,actor:StaffActor) {
  return planIdentityGuard(db,actor.companyId,key,"agent-assignment",'pc_agent_assignment_probe',[actor.assignmentId,actor.userId,actor.companyId,actor.role,actor.authority?.assignmentVersion??null,actor.authority?.assignmentVersion??null,Date.now(),Date.now()]);
}
