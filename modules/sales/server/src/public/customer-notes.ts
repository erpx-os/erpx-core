export type { CustomerNotesView } from '@erpx/sales-server/domain/notes';
/** Customer-scoped note reads are native-owned (`GET /sales/customer-notes`, lane 30); the retained adapter helper serves only the in-unit profile fallback. */
export { customerNotesForOrder } from '@erpx/sales-server/adapters/notes';
