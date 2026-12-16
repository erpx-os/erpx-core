import 'server-only';
import {identitySourceSql} from './native-control-read-plan';
/** Shared iam_members owner projection for the r49 identity_access read-tail
 * family. The native zero-bind kind owns the fixed projection and table;
 * callers pass only a closed-union keyword and a fixed owner alias, so every
 * rendered fragment stays byte-identical to its pre-dedupe literal. No lock,
 * write or caller SQL changes. */
export const iamMembersProjectionSql = () => identitySourceSql('pc_src_iam_members');

/** Render one owner subquery fragment byte-identically to its pre-dedupe
 * literal. `keyword` and `alias` are fixed owner expressions authored by the
 * call site, never caller-supplied SQL. */
export const iamMembersProjectionSourceSql = async (keyword: 'FROM' | 'JOIN', alias: string): Promise<string> =>
  `${keyword} (${await iamMembersProjectionSql()}) ${alias}`;
