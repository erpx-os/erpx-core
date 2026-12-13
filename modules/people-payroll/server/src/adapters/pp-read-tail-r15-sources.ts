import 'server-only';
import contract from './pp-read-tail-r15-sources.json' with { type: 'json' };
/** Canonical byte-identical SELECT-only owner reads shared across People Payroll
 * adapters (G4 read-tail r15). Each constant owns one literal; a consumer imports
 * the constant and keeps no local copy. The remaining literal is a pure read: no
 * INSERT, UPDATE, DELETE, LOCK TABLE, FOR UPDATE/SHARE or advisory lock. The
 * former receipt-replay, active-payee and final-pay validity reads are now
 * owner-native kinds run through `pp-read-tail-r53-native`. The people-snapshot
 * literal's exact bytes now live in the Rust-owned
 * `pp-read-tail-r15-sources.json` contract (`pp_read_tail_r15_sources`), pinned
 * byte-identically in `tests/unit/people_payroll/read-tail-r15-native.test.ts`;
 * this adapter carries no statement token and keeps the export shape unchanged.
 * The sole runtime consumer (`benefits-owner-facts.ts`) embeds the text inside
 * its own composite read, so it cannot move to a native point-read transport
 * without a composition-mounted owner port (outside this owner scope). */
export const PP_RD15_PEOPLE_SNAPSHOT_SQL = contract.ppRd15PeopleSnapshot;
