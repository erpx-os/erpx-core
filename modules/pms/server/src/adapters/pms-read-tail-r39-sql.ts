/** Byte-identical PMS read-tail r39 query heads shared across owner-local sources.
 * Text only: every consumer keeps its own suffix, binds, result type and
 * transaction; nothing is cached or executed here. Variants come from closed
 * unions owned by this module, never caller SQL. Locking reads, the r17-r38
 * fragments and the native read registry stay untouched. */

import contract from "./read-tail-fragments.json" with { type: "json" };

const JOURNAL_IDENTITY_HEAD = contract.pmsJournalIdentityHead;
const IMPORT_JOURNAL_IDENTITY_HEAD = contract.pmsImportJournalIdentityHead;

/** Closed union: the Finance journal identity and its source-image projection
 * share the same two query heads; the image only adds output columns. */
export const pmsJournalIdentityUnionSql = (kind: 'identity' | 'sourceImage'): string => kind === 'identity'
  ? `${JOURNAL_IDENTITY_HEAD} FROM pms_postings d JOIN pms_properties p ON p.id=d.property_id WHERE d.journal_id IS NOT NULL UNION ${IMPORT_JOURNAL_IDENTITY_HEAD} FROM pms_import_batches WHERE state='applied' AND opening_journal_id IS NOT NULL`
  : `${JOURNAL_IDENTITY_HEAD},jsonb_build_object('property',to_jsonb(p),'posting',to_jsonb(d)) source_image FROM pms_postings d JOIN pms_properties p ON p.id=d.property_id WHERE d.journal_id IS NOT NULL UNION ALL ${IMPORT_JOURNAL_IDENTITY_HEAD},to_jsonb(d) FROM pms_import_batches d WHERE state='applied' AND opening_journal_id IS NOT NULL`;
