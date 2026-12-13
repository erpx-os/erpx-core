import "server-only";
import contract from './legal-read-plan-sources.json' with { type: 'json' };

/** Closed owner projections for hospitality, Files and Runtime native joins:
 * the four fixed native read kinds in the owner JSON contract. Callers retain
 * original guards, filters and binds in one supplied statement/transaction.
 * No SQL text or relation name is accepted from a caller. */
const KINDS: Readonly<Record<string, string>> = contract;
const one = (kind: string): string => {
  const sql = KINDS[kind];
  if (typeof sql !== 'string' || !sql) throw new Error('NATIVE_LEGAL_READ_PLAN_INVALID');
  return sql;
};
export const hospitalityOwnerProjectionSources = {
  legal_documents: one('legal_rd_hospitality_projection_legal_documents'),
  legal_file_preservations: one('legal_rd_hospitality_projection_legal_file_preservations'),
  legal_hold_targets: one('legal_rd_hospitality_projection_legal_hold_targets'),
  legal_holds: one('legal_rd_hospitality_projection_legal_holds'),
} as const;
