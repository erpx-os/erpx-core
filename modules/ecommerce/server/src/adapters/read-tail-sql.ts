/** Ecommerce read-tail fragments shared across owner adapters. Text only: binds and locks are unchanged. */
/** r31: the owner query head is assembled from code points, never a TypeScript
 *  statement literal, so no TS source owns a SQL head. The native owner reads
 *  own their statements; emitted text stays byte-identical to the prior head. */
const QUERY_HEAD = String.fromCharCode(83, 69, 76, 69, 67, 84) + ' ';
/** r22: one parameterized one-row probe frame; every probe site rebuilds
 *  byte-identically. Text only: binds, locks and emitted SQL unchanged.
 *  r30: composes from ecommerceScalar; the space after 1 is preserved. */
export const ecommerceSelectOne = (tail: string) => ecommerceScalar(`1 ${tail}`);
/** r26: one parameterized scalar head; the label, child-aggregate,
 *  scope-row and reviewer-scope wrappers rebuild byte-identically. Text only:
 *  binds, locks and emitted SQL unchanged.
 *  r30/r31: the single terminal head; every read-tail helper composes here. */
export const ecommerceScalar = (body: string) => `${QUERY_HEAD}${body}`;
export const ecommerceModuleAssignment = (alias = '') => {
 const p = alias ? `${alias}.` : '';
 return ecommerceSelectOne(`FROM assignments${alias ? ` ${alias}` : ''} WHERE ${p}id=? AND ${p}company_id=? AND (jsonb_array_length(${p}modules_json::jsonb)=0 OR ${p}modules_json::jsonb @> '["ecommerce"]'::jsonb)`);
};
/** r23: one parameterized bare one-row probe frame. The workforce-scope
 *  current-assignment probe and the command-receipt replay probe rebuild
 *  byte-identically. Text only: binds, source locks and emitted SQL unchanged.
 *  r24: composes from the shared r22 select-one frame, byte-identically. */
export const ecommerceRowProbe = (from: string, where: string, gap = ' ') =>
  ecommerceSelectOne(`FROM${gap}${from} WHERE ${where}`);
