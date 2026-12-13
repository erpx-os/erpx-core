/** Shared organization_gpo_rules owner projection for the r50 identity_access
 * read-tail family. The helper owns the single statement token, fixed
 * projection and table; callers pass only a closed-union keyword and a fixed
 * owner alias, so every rendered fragment stays byte-identical to its
 * pre-dedupe literal. No lock, write or caller SQL changes. */
export const organizationGpoRulesProjectionSql = 'SELECT "id","company_id","target_kind","target_id","version","revision","connection_id","gpo_id","user_filter_group_id","computer_target_ou_id","active","directory_config_status","directory_config_error","legacy_position_id","last_actor_id","last_reason","updated_at" FROM organization_gpo_rules';

/** Render one owner subquery fragment byte-identically to its pre-dedupe
 * literal. `keyword` and `alias` are fixed owner expressions authored by the
 * call site, never caller-supplied SQL. */
export const organizationGpoRulesProjectionSourceSql = (keyword: 'FROM' | 'JOIN', alias: string): string =>
  `${keyword} (${organizationGpoRulesProjectionSql}) ${alias}`;
