import 'server-only';
import contract from './pp-read-tail-r21-sources.json' with { type: 'json' };
/** Canonical byte-identical read-only owner fragment shared across People Payroll
 * adapters (G4 read-tail r21): the exact bytes now live in the Rust-owned
 * `pp-read-tail-r21-sources.json` contract (`pp_read_tail_r21_sources`), inlining
 * the former commercial clock bytes; this adapter carries no statement token
 * and keeps the export shape unchanged. Pure read: no writes, locks or binds. */
export const PP_RD21_CLOCK_NOW_MS_SQL = contract.ppRd21ClockNowMs;
