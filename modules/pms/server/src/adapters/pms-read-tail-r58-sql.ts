/** Byte-identical PMS read-tail r58 document-identity FROM/WHERE fragment
 * shared by the Finance invoice source and the r44 payment union document
 * arm. Text only: every consumer keeps its own projection head, UNION kind,
 * binds, result type and transaction; nothing is cached or executed here.
 * The kind is a closed union owned by this module, never caller SQL.
 * Locking reads, the native registry and the r17-r57 fragments stay untouched. */

type DocumentKind = 'invoice' | 'receiptRefund';
const KINDS: Record<DocumentKind, true> = { invoice: true, receiptRefund: true };
const KIND_PREDICATE: Record<DocumentKind, string> = {
  invoice: "d.kind='invoice'",
  receiptRefund: "d.kind IN ('receipt','refund')",
};
export const pmsDocumentIdentityFromSql = (kind: DocumentKind): string => {
  if (!KINDS[kind]) throw new Error('PMS_RD_R58_DOCUMENT_KIND_REQUIRED');
  return `FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE ${KIND_PREDICATE[kind]} AND d.finance_id IS NOT NULL`;
};
