import 'server-only';
import { FINANCE_JOURNALS_JOIN_SQL } from './finance-read-tail-r15-sql';
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot. The fragment is planned by its native zero-bind kind. */
export async function workflowFinalOwnerProjections(){return {
  "flow_routing_finance_journals_j_join": await FINANCE_JOURNALS_JOIN_SQL()
} as const;}
