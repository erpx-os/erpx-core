import 'server-only';
import contract from './pp-read-tail-r19-sources.json' with { type: 'json' };
import { ppRdRound5ExistsByIdAndStatus } from './pp-read-tail-round5-sources';
/** Canonical byte-identical read-only owner fragments shared across People Payroll
 * adapters (G4 read-tail r19). Each constant owns one literal copied verbatim from its
 * former inline copies; consumers import it and keep no local copy. All are pure read
 * guards/projections: no INSERT, UPDATE, DELETE, LOCK TABLE, FOR UPDATE/SHARE or advisory lock.
 * The hr_people FROM literal's exact bytes now live in the Rust-owned
 * `pp-read-tail-r19-sources.json` contract (`pp_read_tail_r19_sources`), pinned
 * byte-identically in `tests/unit/people_payroll/read-tail-r19-native.test.ts`;
 * this adapter carries no statement token for it and keeps the export shape
 * unchanged. The sole runtime consumer file (`identity-snapshot-sources.ts`,
 * pp-internal) embeds the text inside its own composite snapshot reads, so it
 * cannot move to a native point-read transport without a composition-mounted
 * owner port (outside this owner scope). */
/** 16-column hr_people projection aliased p */
export const PP_RD19_HR_PEOPLE_P_FROM_SQL = contract.ppRd19HrPeoplePFrom;
/** active engagement id/version guard literal */
export const PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL = ppRdRound5ExistsByIdAndStatus('hr_engagements', 'version', 'active');
