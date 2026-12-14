import 'server-only';
import { ppRdRound4ByProjectionIdCompany } from './pp-read-tail-round4-sources';
/** Canonical parameterized read-only owner reads shared across People Payroll
 * adapters (G4 read-tail r33). Each builder owns one literal copied verbatim from its
 * former inline copies; consumers import it and keep no local copy. These are pure
 * reads (no INSERT/UPDATE/DELETE, LOCK TABLE, FOR UPDATE/SHARE or advisory lock).
 * Lock-bearing reads, cross-owner predicates and r1-r32 modules stay untouched. */

/** Four-column projection by id+company; the bind order is always (id, company_id).
 * The identical head now renders from the round-4 owner builder; this name stays
 * as the r33 consumer-facing alias. */
export const ppRd33FourColByIdCompany = (cols: string, table: string) =>
  ppRdRound4ByProjectionIdCompany(cols, table);

