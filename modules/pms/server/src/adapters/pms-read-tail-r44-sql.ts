/** Byte-identical PMS read-tail r44 query heads shared across owner-local sources.
 * Text only: every consumer keeps its own CTE aliases, suffix, binds, result type
 * and transaction; nothing is cached or executed here. Variants come from closed
 * unions owned by this module, never caller SQL. Locking reads, feature/native
 * reads and the r17-r43 fragments stay untouched. */
import { pmsDocumentIdentityFromSql } from './pms-read-tail-r58-sql';

/** Rank 2: payment identity/source-image union. Identity keeps UNION and the
 * optional document-id alias; the image keeps UNION ALL and the document,
 * transfer and balance extras. */
type PaymentUnionKind = 'identity' | 'sourceImage';
const PAYMENT_UNION: Record<PaymentUnionKind, string> = {
  identity: 'UNION',
  sourceImage: 'UNION ALL',
};
const PAYMENT_TRANSFER_ALIAS: Record<PaymentUnionKind, string> = {
  identity: '',
  sourceImage: ' d',
};
export const pmsPaymentUnionSql = (kind: PaymentUnionKind, aliasDocumentId = kind === 'sourceImage'): string => {
  const document = kind === 'identity'
    ? `p.company_id,d.finance_id${aliasDocumentId ? ' id' : ''}`
    : "p.company_id,d.finance_id id,jsonb_build_object('property',to_jsonb(p),'document',to_jsonb(d)) source_image";
  const transfer = kind === 'identity'
    ? 'company_id,finance_payment_id'
    : 'company_id,finance_payment_id,to_jsonb(d)';
  const balance = kind === 'identity'
    ? 'p.company_id,b.finance_payment_id'
    : "p.company_id,b.finance_payment_id,jsonb_build_object('property',to_jsonb(p),'balance',to_jsonb(b))";
  const union = PAYMENT_UNION[kind];
  return `SELECT ${document} ${pmsDocumentIdentityFromSql('receiptRefund')} ${union} SELECT ${transfer} FROM pms_transfer_requests${PAYMENT_TRANSFER_ALIAS[kind]} WHERE finance_payment_id IS NOT NULL ${union} SELECT ${balance} FROM pms_import_balances b JOIN pms_properties p ON p.id=b.property_id WHERE b.finance_payment_id IS NOT NULL`;
};


