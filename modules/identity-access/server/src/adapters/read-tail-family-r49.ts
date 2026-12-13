/** Shared iam_members owner projection for the r49 identity_access read-tail
 * family. The helper owns the single statement token, fixed projection and
 * table; callers pass only a closed-union keyword and a fixed owner alias, so
 * every rendered fragment stays byte-identical to its pre-dedupe literal. No
 * lock, write or caller SQL changes. */
export const iamMembersProjectionSql = 'SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members';

/** Render one owner subquery fragment byte-identically to its pre-dedupe
 * literal. `keyword` and `alias` are fixed owner expressions authored by the
 * call site, never caller-supplied SQL. */
export const iamMembersProjectionSourceSql = (keyword: 'FROM' | 'JOIN', alias: string): string =>
  `${keyword} (${iamMembersProjectionSql}) ${alias}`;
