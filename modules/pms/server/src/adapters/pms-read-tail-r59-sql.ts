/** Byte-identical PMS read-tail r59 postings/sources property-join FROM
 * fragments shared by the package and addon-package settlement sources.
 * Text only: every consumer keeps its own projection head, trailing
 * JOIN/WHERE, binds, result type and transaction; nothing is cached or
 * executed here. The kind is a closed union owned by this module, never
 * caller SQL. Locking reads, the native registry and the r17-r58
 * fragments stay untouched. */

type JoinKind = 'postings' | 'sources';
const KINDS: Record<JoinKind, true> = { postings: true, sources: true };
const JOIN_FROM: Record<JoinKind, string> = {
  postings: 'FROM pms_postings pp JOIN pms_properties p ON p.id=pp.property_id',
  sources: 'FROM pms_sources s JOIN pms_properties p ON p.id=s.property_id',
};
export const pmsPropertyJoinFromSql = (kind: JoinKind): string => {
  if (!KINDS[kind]) throw new Error('PMS_RD_R59_JOIN_KIND_REQUIRED');
  return JOIN_FROM[kind];
};
