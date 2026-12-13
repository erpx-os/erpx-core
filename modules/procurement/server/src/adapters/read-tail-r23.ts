/** Procurement read-tail r23 shared fragments. Read-only text only: each builder
 * renders the exact original statement so binds, ordering, locks and writes are
 * unchanged. The r17/r18/r19/r20/r21/r22 helpers stay untouched. */
import {billMatchReceiptHead} from './read-tail-r50';
/** Bill-match receipt binding witness; renders the exact EXISTS/NOT EXISTS text.
 * No binds, locks or writes. */
export const billReceiptBinding = (negated: boolean, inner: string, outer: string) =>
  `${negated ? "NOT " : ""}EXISTS(${billMatchReceiptHead(inner)} WHERE ${inner}.match_id=${outer}.id AND ${inner}.fulfillment_id=${outer}.fulfillment_id)`;
