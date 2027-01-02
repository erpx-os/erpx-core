import 'server-only';
import type { ManagementSnapshot } from "@erpx/identity-access-ui/lib/user-management";

/** Native management snapshot for the current Holding request. */
export async function readManagement(
  _db: unknown,
  actor: { holdingId?: string | null },
): Promise<ManagementSnapshot> {
  if (!actor.holdingId) {
    throw Object.assign(
      new Error('The native user-management service requires a Holding context.'),
      { code: 'NATIVE_USER_MANAGEMENT_REQUIRED', status: 503 },
    );
  }
  const { headers } = await import('next/headers');
  const { nativeUserManagementReadForHolding } = await import('../adapters/native-user-management');
  return nativeUserManagementReadForHolding(await headers(), actor.holdingId);
}
