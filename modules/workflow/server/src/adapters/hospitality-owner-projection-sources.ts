import "server-only";
import {approvalDecisionsSql, approvalInstancesSql, approvalStepsSql, auditEventsSql} from './approval-projection-sources';
/** Closed owner projections for hospitality, Files and Runtime native joins. Callers retain original guards, filters and binds in one supplied statement/transaction. No SQL or table input is accepted. Each value is planned by its native zero-bind projection kind. */
export async function hospitalityOwnerProjectionSources() {
  const [approval_decisions, approval_instances, approval_steps, audit_events] = await Promise.all([
    approvalDecisionsSql(), approvalInstancesSql(), approvalStepsSql(), auditEventsSql()]);
  return {
    approval_decisions,
    approval_instances,
    approval_steps,
    audit_events,
  } as const;
}
