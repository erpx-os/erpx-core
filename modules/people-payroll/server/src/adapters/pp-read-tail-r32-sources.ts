import 'server-only';
import contract from './pp-read-tail-r32-sources.json' with { type: 'json' };
/** Canonical parameterized read-only owner read shared across People Payroll
 * adapters (G4 read-tail r32): the template's exact bytes now live in the
 * Rust-owned `pp-read-tail-r32-sources.json` contract
 * (`pp_read_tail_r32_sources`), pinned byte-identically in
 * `tests/unit/people_payroll/read-tail-r32-dedupe.test.ts`; this adapter
 * carries no statement token and keeps the export shape unchanged. This
 * shim only substitutes the fixed owner fragments (columns, table, first
 * and second predicate columns), in that order; every call site keeps its
 * own binds (`col=? AND company_id=?`, or the reversed company-first form).
 * Pure read: no writes, locks or binds. Lock-bearing reads stay untouched. */

/** Two-column projection by two predicates; c1/c2 fix the bind order. */
export const ppRd32TwoColProjection = (cols: string, table: string, c1: string, c2: string) =>
  contract.ppRd32TwoColProjection
    .split('{cols}').join(cols)
    .split('{table}').join(table)
    .split('{c1}').join(c1)
    .split('{c2}').join(c2);
