import 'server-only';
import {approvalInstancesSql, approvalStepsSql} from './approval-projection-sources';
import { nativeWorkflowFragmentSql } from './native-workflow-read';
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot. Each fragment is planned by its native fragment kind. The planning promise carries a rejection sink so a module-level snapshot that is never awaited cannot surface as an unhandled rejection; awaiters still observe failures. */
export function peoplePayrollFinalOwnerProjections(){
  const planned = (async () => {
    const [payrollCancellation, peopleLifecycle, steps, instances] = await Promise.all([
      nativeWorkflowFragmentSql('wf_native_frag_payroll_cancellation_from'),
      nativeWorkflowFragmentSql('wf_native_frag_people_lifecycle_from'),
      approvalStepsSql(),
      approvalInstancesSql(),
    ]);
    return {
    "payroll_cancellation_flow_routes_f_from": payrollCancellation,
    "people_lifecycle_command_receipts_from": peopleLifecycle,
    "workflow_approvals_facts_approval_steps_from": `FROM (${steps}) approval_steps`,
    "workflow_approvals_facts_approval_instances_from": `FROM (${instances}) approval_instances`
    } as const;
  })();
  planned.catch(() => undefined);
  return planned;
}
