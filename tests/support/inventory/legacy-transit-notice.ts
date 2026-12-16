/**
 * FIXTURE-ONLY ORACLE — retained pre-cutover inventory transit handoff notice.
 *
 * Production notice generation now belongs to the native
 * `inventory_transit_notification_statement` port (server-collaboration). This
 * copy seeds the same notification for the isolated legacy-transit harness
 * without a production TS writer in modules/collaboration/server/src.
 *
 * Tracked for removal by `retire.collaboration.residual-writers`: delete once
 * the legacy-transit harness is retired or seeds through the native port.
 */
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
// Former inventoryReadProjection.transitNotificationSource literal inlined:
// the inventory public projection subpath was deleted (58dac1c709) and the
// native port owns the statement; this fixture oracle keeps the same FROM.
const transitNotificationSource = "FROM inventory_transit d";
const transitReaders = "JOIN assignments a ON a.company_id=d.company_id AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id IN (d.source_branch_id,d.target_branch_id))) AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'inventory.read')";

export function inventoryTransitSources(db: SqlDatabase) {
  return {
    async prepareTransitNotice(key: string, id: string) {
      return db.prepare(`INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT DISTINCT ?||'-'||a.user_id,d.company_id,a.user_id,'inventory_transit',d.id,d.version,'Transport handoff updated: inspect dispatch, receipt and discrepancy evidence',d.updated_at ${transitNotificationSource} ${transitReaders} WHERE d.id=? ON CONFLICT DO NOTHING`)
        .bind(key, id);
    },
  };
}
