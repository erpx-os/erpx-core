/** PMS record-by-property join heads still embedded by TypeScript source
 * readers. Text only: every consumer keeps its own suffix, binds, result type
 * and transaction; nothing is cached or executed here. Variants come from a
 * closed union, never caller SQL. The occupancy-evidence, room-count,
 * transfer-list and CRM attachment-image heads retired to the mounted native
 * read registry (`native_read_sql.rs` / `native_read_dynamic_sql.rs` behind
 * the PMS command-plan route). Locking reads stay at call sites. */
import { pmsRecordPropertyJoinFromSql } from './pms-read-tail-r60-sql';
import contract from "./read-tail-fragments.json" with { type: "json" };
type JoinHead = 'sourceIdentity' | 'crmGuestSource';
const OWNER_JOIN_HEAD: Record<Exclude<JoinHead, 'crmGuestSource'>, string> = {
  sourceIdentity: `${contract.pmsRecordPropertyJoinHead}${pmsRecordPropertyJoinFromSql('records')}`,
};
export const pmsRecordPropertyJoinSql = (kind: JoinHead): string => {
  if (kind === 'crmGuestSource') return contract.crmGuestJoinSource;
  return OWNER_JOIN_HEAD[kind];
};
