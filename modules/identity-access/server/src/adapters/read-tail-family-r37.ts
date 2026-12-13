/** Shared owner projections for the r37 identity_access read-tail family. Each
 * helper owns the single statement token, fixed projection and table; callers
 * pass only a closed-union keyword and a fixed owner alias, so every rendered
 * fragment stays byte-identical to its pre-dedupe literal. No lock, write or
 * caller SQL changes. */
export const peopleDirectoryOperationsProjectionSql = 'SELECT "id","company_id","connection_id","connection_version","state_version","version","status","definition","evidence","review_id","created_by","assignment_id","created_at","updated_at","attempts","next_attempt_at","last_error","result","approval_mode","mfa_session_id","steps","provision_id" FROM people_directory_operations';

/** Render one owner subquery fragment byte-identically to its pre-dedupe
 * literal. `keyword` and `alias` are fixed owner expressions authored by the
 * call site, never caller-supplied SQL. */
export const peopleDirectoryOperationsProjectionSourceSql = (keyword: 'FROM' | 'JOIN', alias: string): string =>
  `${keyword} (${peopleDirectoryOperationsProjectionSql}) ${alias}`;

export const iamIdentitiesProjectionSql = 'SELECT "id","company_id","connection_id","external_id","username","name","email","enabled","groups_json","observed_at","user_id","person_id" FROM iam_identities';

/** Render one owner subquery fragment byte-identically to its pre-dedupe
 * literal. `keyword` and `alias` are fixed owner expressions authored by the
 * call site, never caller-supplied SQL. */
export const iamIdentitiesProjectionSourceSql = (keyword: 'FROM' | 'JOIN', alias: string): string =>
  `${keyword} (${iamIdentitiesProjectionSql}) ${alias}`;
