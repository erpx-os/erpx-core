import 'server-only';
import {identitySourceSql} from './native-control-read-plan';
/** Shared assignments owner projection for the r48 identity_access read-tail
 * family. The native zero-bind kind owns the fixed projection and table;
 * callers pass only a closed-union keyword and a fixed owner alias, so every
 * rendered fragment stays byte-identical to its pre-dedupe literal. No lock,
 * write or caller SQL changes. */
export const assignmentsProjectionSql = () => identitySourceSql('pc_src_assignments');

/** Render one owner subquery fragment byte-identically to its pre-dedupe
 * literal. `keyword` and `alias` are fixed owner expressions authored by the
 * call site, never caller-supplied SQL. */
export const assignmentsProjectionSourceSql = async (keyword: 'FROM' | 'JOIN', alias: string): Promise<string> =>
  `${keyword} (${await assignmentsProjectionSql()}) ${alias}`;
