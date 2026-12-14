/** Byte-identical PMS read-tail r44 query heads shared across owner-local sources.
 * Text only: every consumer keeps its own CTE aliases, suffix, binds, result type
 * and transaction; nothing is cached or executed here. Variants come from closed
 * unions owned by this module, never caller SQL. Locking reads, feature/native
 * reads and the r17-r43 fragments stay untouched. */
import { pmsDocumentIdentityFromSql } from './pms-read-tail-r58-sql';
import contract from "./read-tail-fragments.json" with { type: "json" };

/** Rank 2: payment identity/source-image union. Identity keeps UNION and the
 * optional document-id alias; the image keeps UNION ALL and the document,
 * transfer and balance extras. */
type PaymentUnionKind = 'identity' | 'sourceImage';
export const pmsPaymentUnionSql = (kind: PaymentUnionKind, aliasDocumentId = kind === 'sourceImage'): string => {
  const head = kind === 'identity'
    ? (aliasDocumentId ? contract.pmsPaymentUnionHeadIdentityAlias : contract.pmsPaymentUnionHeadIdentity)
    : contract.pmsPaymentUnionHeadSourceImage;
  const tail = kind === 'identity' ? contract.pmsPaymentUnionTailIdentity : contract.pmsPaymentUnionTailSourceImage;
  return `${head}${pmsDocumentIdentityFromSql('receiptRefund')}${tail}`;
};


