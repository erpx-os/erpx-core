import "server-only";
import {auditEventsSql} from './approval-projection-sources';
import contract from '../workflow-read-fragments-sql.json' with { type: 'json' };
/** Closed owner projections for hospitality, Files and Runtime native joins. Callers retain original guards, filters and binds in one supplied statement/transaction. No SQL or table input is accepted. */
export const hospitalityOwnerProjectionSources = {
  approval_decisions: contract.approvalDecisions,
  approval_instances: contract.approvalInstances,
  approval_steps: contract.approvalSteps,
  audit_events: auditEventsSql,
} as const;
