import contract from './marketing-select-head.json' with {type:'json'};
import { marketingSelectHeadSql } from './select-head-sql';

/** Closed owner-local projection-source head (r40, delegated in r59). The four
 * Marketing owner projections share the registered selection head: a caller
 * picks an owner-owned column list and table, and the helper emits the original
 * quoted projection byte for byte through marketingSelectHeadSql. No caller
 * SQL, predicate or relation name crosses this boundary. The hospitality,
 * last-audit and commercial sources stay byte-identical, while locks,
 * command_receipts settlement and native read ports stay untouched.
 * Fam3: the quoted-column frame, separator and FROM frame live in the
 * native owner contract; this generic helper stays for admitted callers. */
const fill = (template: string, values: Record<string, string>): string =>
  template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);

export function marketingProjectionSourceSql(columns: readonly string[], table: string): string {
  return marketingSelectHeadSql(columns.map((column) => fill(contract.quotedColumn, {column})).join(contract.columnSeparator), fill(contract.projectionFrom, {table}));
}
