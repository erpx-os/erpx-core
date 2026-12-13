/** PMS record-by-property join heads still embedded by TypeScript source
 * readers. Text only: every consumer keeps its own suffix, binds, result type
 * and transaction; nothing is cached or executed here. Variants come from a
 * closed union, never caller SQL. The occupancy-evidence, room-count,
 * transfer-list and CRM attachment-image heads retired to the mounted native
 * read registry (`native_read_sql.rs` / `native_read_dynamic_sql.rs` behind
 * the PMS command-plan route). Locking reads stay at call sites. */
import { pmsRecordPropertyJoinFromSql } from './pms-read-tail-r60-sql';
type JoinHead = 'sourceIdentity' | 'crmGuestSource';
const OWNER_JOIN_HEAD: Record<Exclude<JoinHead, 'crmGuestSource'>, string> = {
  sourceIdentity: `SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  ${pmsRecordPropertyJoinFromSql('records')}`,
};
const CRM_GUEST_HEAD = {
  projection: 'guest.id,property.company_id,property.branch_id,property.id property_id',
  record: 'guest',
  property: 'property',
} as const;
export const pmsRecordPropertyJoinSql = (kind: JoinHead): string => {
  if (kind === 'crmGuestSource') {
    const { projection, record, property } = CRM_GUEST_HEAD;
    return `SELECT ${projection} FROM pms_records ${record} JOIN pms_properties ${property} ON ${property}.id=${record}.property_id`;
  }
  return OWNER_JOIN_HEAD[kind];
};
