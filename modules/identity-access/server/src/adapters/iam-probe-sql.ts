/** Owner-local fixed authorization probes. Lane 142 retired every probe
 * except revokedSessionProbeSql below (zero production call sites; the
 * native control read-plan registry in control_read_plan.rs owns those
 * statements now, and the read-tail r13-r23 dedupe tests hold the byte
 * oracles). The surviving probe stays byte-identical for its live
 * record-source-authority caller. */
/** Parameterized revoked-session probe. The SELECT-bearing head is owned
 * by the native zero-bind kind pc_guard_revoked_session_probe_head; this
 * helper appends only the three fixed placeholder tokens from owner
 * callers. The qmark caller wraps this probe in NOT EXISTS. No lock,
 * write or control-plane read is changed. */
import {identitySourceSql} from './native-control-read-plan';
export const revokedSessionProbeSql = async (sessionParam: string, companyParam: string, userParam: string) =>
  `${await identitySourceSql('pc_guard_revoked_session_probe_head')}${sessionParam} AND company_id=${companyParam} AND user_id=${userParam}`;
