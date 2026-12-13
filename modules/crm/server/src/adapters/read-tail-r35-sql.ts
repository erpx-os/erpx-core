/** G4 / retire.crm.read-tail-r35 byte-identical read head.
 *
 * The former read head delegates to the canonical owner renderer in r46, so this
 * module carries no SQL token of its own. Callers still pass their own
 * alias and suffix, and rendered SQL and bind order stay byte-identical
 * to the retired inline literals. Locks, command-receipt reads, native
 * command kinds and the r8-r34 families are untouched.
 */
import { crmSelectBodySql } from './read-tail-r46-sql';

/** Assignment-module membership EXISTS predicate shared by the metric bare
 * guard and the aliased prefix used by metric/analytics purchases. The inner
 * `1 FROM` plan comes from the canonical r46 renderer; the EXISTS wrapper and caller-supplied suffix
 * stay verbatim. */
export const crmAssignmentModuleExistsSql = (alias: string, suffix: string) => {
  const q = alias ? `${alias}.` : '';
  return `EXISTS(${crmSelectBodySql(`1 FROM assignments${alias ? ` ${alias}` : ''} WHERE ${q}id=? AND (jsonb_array_length(${q}modules_json::jsonb)=0 OR ${q}modules_json::jsonb @> jsonb_build_array(${suffix}`)}`;
};
