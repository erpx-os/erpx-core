import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';

/** Retained Account/SSO device *binding* reads only.
 *
 * The saved-account command surface (`read`/`initialize`/`activate`/`reserve`/
 * `complete`/`release`/`remove`), its signed browser cookie, the cross-Holding
 * child-session invalidation and the first SSO adoption of a pre-migration
 * signed parent are native: `account_device_http.rs` over
 * `application/account_auth` plus `adapters/account_revocation_postgres.rs` own
 * every write, `account_sso_postgres.rs` adopts an unbound parent in the
 * authorize unit, and the Account route forwards each request to that runtime.
 * Only the SSO device-eligibility check below still runs inside a retained
 * TypeScript transaction. */

export async function deviceSessionSelected(database: SqlDatabase, sessionId: string, required = false) {
  const row = await executeNativeFirst<{ active_session_id: string | null }>(database, await planIdentityControlRead('pc_device_active_session', [sessionId]));
  return row ? row.active_session_id === sessionId : !required;
}
