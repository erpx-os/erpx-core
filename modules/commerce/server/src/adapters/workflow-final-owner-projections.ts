import 'server-only';
import {COMMERCE_FULFILLMENTS_SQL} from './projection-source-dedupe-sql';
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot.
 * The inner projection is the canonical COMMERCE_FULFILLMENTS_SQL composed verbatim. */
export function workflowFinalOwnerProjections(){return {
  "flow_routing_commerce_fulfillments_f_from": `FROM (${COMMERCE_FULFILLMENTS_SQL}) f`
} as const;}
