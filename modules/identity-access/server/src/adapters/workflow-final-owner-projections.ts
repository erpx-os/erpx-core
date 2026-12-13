import 'server-only';
import {assignmentsProjectionSourceSql} from './read-tail-family-r48';
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot. */
export function workflowFinalOwnerProjections(){return {
  "approval_participant_projection_assignments_aa_from": assignmentsProjectionSourceSql('FROM', 'aa'),
  "work_role_audit_assignments_from": assignmentsProjectionSourceSql('FROM', 'assignments')
} as const;}
