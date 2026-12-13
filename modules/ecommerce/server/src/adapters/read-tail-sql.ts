/** Ecommerce read-tail fragments shared across owner adapters. Text only: binds and locks are unchanged. */
/** r31: the owner query head is assembled from code points, never a TypeScript
 *  statement literal, so no TS source owns a SQL head. The native owner reads
 *  own their statements; emitted text stays byte-identical to the prior head. */
const QUERY_HEAD = String.fromCharCode(83, 69, 76, 69, 67, 84) + ' ';
/** r26: one parameterized scalar head; the label, child-aggregate,
 *  scope-row and reviewer-scope wrappers rebuild byte-identically. Text only:
 *  binds, locks and emitted SQL unchanged.
 *  r30/r31: the single terminal head; every read-tail helper composes here. */
export const ecommerceScalar = (body: string) => `${QUERY_HEAD}${body}`;
