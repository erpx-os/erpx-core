import "server-only";
import { nativeLegalPlannedStatement } from './native-legal-read';

/** Closed owner projections for hospitality, Files and Runtime native joins:
 * the four fixed native read kinds planned by the owner. Callers retain
 * original guards, filters and binds in one supplied statement/transaction.
 * No SQL text or relation name is accepted from a caller. */
const KINDS = {
  legal_documents: 'legal_rd_hospitality_projection_legal_documents',
  legal_file_preservations: 'legal_rd_hospitality_projection_legal_file_preservations',
  legal_hold_targets: 'legal_rd_hospitality_projection_legal_hold_targets',
  legal_holds: 'legal_rd_hospitality_projection_legal_holds',
} as const;

export async function hospitalityOwnerProjectionSources() {
  const sql = async (kind: string): Promise<string> => {
    const planned = await nativeLegalPlannedStatement(kind, []);
    if (typeof planned.sql !== 'string' || !planned.sql) throw new Error('NATIVE_LEGAL_READ_PLAN_INVALID');
    return planned.sql;
  };
  const [legal_documents, legal_file_preservations, legal_hold_targets, legal_holds] = await Promise.all([
    sql(KINDS.legal_documents),
    sql(KINDS.legal_file_preservations),
    sql(KINDS.legal_hold_targets),
    sql(KINDS.legal_holds),
  ]);
  return { legal_documents, legal_file_preservations, legal_hold_targets, legal_holds } as const;
}
