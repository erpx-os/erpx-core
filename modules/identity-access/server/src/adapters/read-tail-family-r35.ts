/** Shared query heads for the r35 identity_access read-tail families. Each
 * helper owns one statement token and pins the fixed projection/table/predicates;
 * a closed-union discriminator selects the exact pre-dedupe head so rendered SQL
 * stays byte-identical and bind order stays fixed. No lock, write, session
 * authority, native kind or earlier-round helper changes. */

/** Retired in lane 142: scopeBranchExistsSql lost all production call sites;
 * its ancestor fragments live in the native control read-plan registry
 * (control_read_plan.rs). Only hrSeatExistsSql below remains live.
 * tests/unit/identity_access/read-tail-r35-dedupe.test.ts holds the byte
 * oracles. */

/** Fixed HR appointment seat head shared by the two stored-authority probes;
 * each caller keeps its own already-authorized WHERE tail and bind list. */
import {identitySourceSql} from './native-control-read-plan';

export const hrSeatExistsSql = async (seatsFrom: string, peopleJoin: string, engagementJoin: string): Promise<string> =>
  `${await identitySourceSql('pc_tail_r35_hr_seat_head')} ${seatsFrom} ${peopleJoin} ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL ${engagementJoin} ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'`;

/** Retired in lane 142: iamRoleAllowsAliasSql callers now plan
 * PC_ROLE_ALLOWS_ALLOWED / PC_ROLE_ALLOWS_OK in the native registry. */
