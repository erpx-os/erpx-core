import 'server-only';
import contract from './pp-read-tail-r16-sources.json' with { type: 'json' };
/** Canonical byte-identical hr_people JOIN projection shared across People Payroll
 * snapshot-source adapters (G4 read-tail r16). The literal's exact bytes now live
 * in the Rust-owned `pp-read-tail-r16-sources.json` contract
 * (`pp_read_tail_r16_sources`), pinned byte-identically in
 * `tests/unit/people_payroll/read-tail-r16-native.test.ts`; this adapter carries
 * no statement token and keeps the export shape unchanged. The sole runtime
 * consumer (`identity-snapshot-sources.ts`, pp-internal) embeds the text inside
 * its own composite snapshot reads, so it cannot move to a native point-read
 * transport without a composition-mounted owner port (outside this owner
 * scope). Pure read projection: no writes, locks or binds. */
export const PP_RD16_HR_PEOPLE_P_JOIN_SQL = contract.ppRd16HrPeoplePJoin;
