/** Shared assignments owner projection for the r48 identity_access read-tail
 * family. The helper owns the single statement token, fixed projection and
 * table; callers pass only a closed-union keyword and a fixed owner alias, so
 * every rendered fragment stays byte-identical to its pre-dedupe literal. The
 * same inner projection is pinned byte-identically in the native registry
 * (control_read_plan.rs subqueries). No lock, write, caller SQL or earlier
 * round helper changes. */
export const assignmentsProjectionSql = 'SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments';

/** Render one owner subquery fragment byte-identically to its pre-dedupe
 * literal. `keyword` and `alias` are fixed owner expressions authored by the
 * call site, never caller-supplied SQL. */
export const assignmentsProjectionSourceSql = (keyword: 'FROM' | 'JOIN', alias: string): string =>
  `${keyword} (${assignmentsProjectionSql}) ${alias}`;
