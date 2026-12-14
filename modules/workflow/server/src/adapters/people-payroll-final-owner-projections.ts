import 'server-only';
import contract from '../workflow-read-fragments-sql.json' with { type: 'json' };
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot. */
export function peoplePayrollFinalOwnerProjections(){return {
  "payroll_cancellation_flow_routes_f_from": contract.payrollCancellationFlowRoutesFrom,
  "people_lifecycle_command_receipts_from": contract.peopleLifecycleCommandReceiptsFrom,
  "workflow_approvals_facts_approval_steps_from": `FROM (${contract.approvalSteps}) approval_steps`,
  "workflow_approvals_facts_approval_instances_from": `FROM (${contract.approvalInstances}) approval_instances`
} as const;}
