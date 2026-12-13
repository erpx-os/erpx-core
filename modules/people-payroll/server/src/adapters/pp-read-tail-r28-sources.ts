import 'server-only';
import contract from './pp-read-tail-r28-sources.json' with { type: 'json' };
/** Canonical parameterized SELECT-only owner read fragment shared across People Payroll
 * adapters (G4 read-tail r28): the template's exact bytes now live in the Rust-owned
 * `pp-read-tail-r28-sources.json` contract (`pp_read_tail_r28_sources`), pinned
 * byte-identically in `tests/unit/people_payroll/read-tail-r28-dedupe.test.ts`;
 * this adapter carries no statement token and keeps the export shape unchanged.
 * This shim only substitutes the fixed owner fragments (table, id expression,
 * extra predicate), in that order; every call site keeps its own binds. Pure
 * read: no writes, locks or binds. Lock-bearing reads stay untouched. */

/** Payroll source-owner existence witness; `idSql` is a raw id expression, `extra` a predicate. */
export const ppRd28SourceExistsByIdSql = (table: string, idSql: string, extra: string) =>
  contract.ppRd28SourceExistsById
    .split('{table}').join(table)
    .split('{idSql}').join(idSql)
    .split('{extra}').join(extra);
