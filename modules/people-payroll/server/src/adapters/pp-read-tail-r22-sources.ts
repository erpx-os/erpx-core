import 'server-only';
import contract from './pp-read-tail-r22-sources.json' with { type: 'json' };
/** Canonical byte-identical SELECT-only owner fragments shared across People Payroll
 * adapters (G4 read-tail r22): the literals' exact bytes now live in the Rust-owned
 * `pp-read-tail-r22-sources.json` contract (`pp_read_tail_r22_sources`); this adapter
 * carries no statement token and keeps the export shape unchanged. Consumers embed the
 * text inside composite snapshot/projection reads, so they cannot move to a native
 * point-read transport without a composition-mounted owner port (outside this scope).
 * Pure reads: no writes, locks or binds. */
export const PP_RD22_LEAVE_REQUESTS_PROJECTION_SQL = contract.ppRd22LeaveRequestsProjection;
