import 'server-only';
import {identitySourceSql} from './native-control-read-plan';
/** Shared owner projections for the r37 identity_access read-tail family. Each
 * native zero-bind kind owns the fixed projection and table; callers pass only
 * a closed-union keyword and a fixed owner alias, so every rendered fragment
 * stays byte-identical to its pre-dedupe literal. No lock, write or caller SQL
 * changes. */
export const peopleDirectoryOperationsProjectionSql = () => identitySourceSql('pc_src_pd_operations');

/** Render one owner subquery fragment byte-identically to its pre-dedupe
 * literal. `keyword` and `alias` are fixed owner expressions authored by the
 * call site, never caller-supplied SQL. */
export const peopleDirectoryOperationsProjectionSourceSql = async (keyword: 'FROM' | 'JOIN', alias: string): Promise<string> =>
  `${keyword} (${await peopleDirectoryOperationsProjectionSql()}) ${alias}`;

export const iamIdentitiesProjectionSql = () => identitySourceSql('pc_src_iam_identities');

/** Render one owner subquery fragment byte-identically to its pre-dedupe
 * literal. `keyword` and `alias` are fixed owner expressions authored by the
 * call site, never caller-supplied SQL. */
export const iamIdentitiesProjectionSourceSql = async (keyword: 'FROM' | 'JOIN', alias: string): Promise<string> =>
  `${keyword} (${await iamIdentitiesProjectionSql()}) ${alias}`;
