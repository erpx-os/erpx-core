import 'server-only';
/** Spaced-column `organization_nodes` projection shared by the owner snapshot source maps.
 * Only the SQL alias (and FROM/JOIN keyword) varies, and both are owner-supplied
 * literals, never caller input. Text only: callers keep their own scope/authority
 * filters and supplied statements. */
export const ORG_NODES_SPACED_CLAUSE = (join: 'FROM' | 'JOIN', alias: string) =>
  `${join} (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) ${alias}`;
