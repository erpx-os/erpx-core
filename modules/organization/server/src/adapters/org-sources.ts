import "server-only";
import {ownerProjection} from './organization-column-alias-families-r35';

/** Canonical fixed SQL projections shared by the owner projection source maps.
 * Callers keep their own scope/authority filters and supplied transactions. */
export const ORG_NODES_SOURCE =
  ownerProjection('"id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision"','organization_nodes');
export const ORG_POSITIONS_SOURCE =
  ownerProjection('"id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required"','organization_positions');
/** The Company display-name read is native-owned (`org_read_node_display_name`
 * in `organization_owner_write.rs`); its SQL no longer lives here. */
