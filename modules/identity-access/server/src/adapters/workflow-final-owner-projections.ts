import 'server-only';
import {assignmentsProjectionSourceSql} from './read-tail-family-r48';
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot. Each fragment is planned by its native zero-bind kind. */
export async function workflowFinalOwnerProjections(){
  const [approval_participant_projection_assignments_aa_from, work_role_audit_assignments_from] = await Promise.all([
    assignmentsProjectionSourceSql('FROM', 'aa'),
    assignmentsProjectionSourceSql('FROM', 'assignments')]);
  return {
  "approval_participant_projection_assignments_aa_from": approval_participant_projection_assignments_aa_from,
  "work_role_audit_assignments_from": work_role_audit_assignments_from
} as const;}
