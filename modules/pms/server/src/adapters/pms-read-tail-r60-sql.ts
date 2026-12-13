/** Byte-identical PMS read-tail r60 records property-join FROM fragment
 * shared by the addon-package settlement records CTE and the r45
 * sourceIdentity join head. Text only: every consumer keeps its own
 * projection head, trailing CTE/WHERE, binds, result type and
 * transaction; nothing is cached or executed here. The kind is a closed
 * union owned by this module, never caller SQL. Locking reads, the
 * native registry and the r17-r59 fragments stay untouched. */

type JoinKind = 'records';
const KINDS: Record<JoinKind, true> = { records: true };
const JOIN_FROM: Record<JoinKind, string> = {
  records: 'FROM pms_records r JOIN pms_properties p ON p.id=r.property_id',
};
export const pmsRecordPropertyJoinFromSql = (kind: JoinKind): string => {
  if (!KINDS[kind]) throw new Error('PMS_RD_R60_JOIN_KIND_REQUIRED');
  return JOIN_FROM[kind];
};
