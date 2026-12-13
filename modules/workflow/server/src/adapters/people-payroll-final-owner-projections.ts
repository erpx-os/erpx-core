import 'server-only';
import {fragments} from './read-fragments';
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot. */
export function peoplePayrollFinalOwnerProjections(){return {
  "payroll_cancellation_flow_routes_f_from": fragments.payrollCancellationFlowRoutesFrom,
  "people_lifecycle_command_receipts_from": fragments.peopleLifecycleCommandReceiptsFrom,
  "workflow_approvals_facts_approval_steps_from": `FROM (${fragments.approvalSteps}) approval_steps`,
  "workflow_approvals_facts_approval_instances_from": `FROM (${fragments.approvalInstances}) approval_instances`
} as const;}
