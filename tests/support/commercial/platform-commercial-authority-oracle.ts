/**
 * TEST ORACLE — lane 289 retired the TS `platform-commercial-authority`
 * adapter (Rust successor `platform_commercial_authority.rs`). This copy is
 * retained only so `provider-legacy-grants.test.ts` can keep exercising the
 * platform commercial lease against a real database. The three lock kinds
 * removed from the TS planner registry (`pc_lock_provider_contexts`,
 * `pc_lock_platform_commercial_share`, `pc_session_ids_lock_json`) execute
 * the Rust `control_read_plan.rs` registry SQL directly on the lease client;
 * every other kind still goes through `planIdentityControlRead`.
 */
import type { QueryResult } from "pg";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import { transactionDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import { executeNativeQuery } from "@erpx/platform-runtime-server/public/native-plan";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { iamRole, loadIamAuthority } from "@erpx/identity-access-server/adapters/iam-store";
import { sessionLifetime } from "@erpx/identity-access-server/domain/product-sso";
import { planIdentityControlRead } from "../../../modules/identity-access/server/src/adapters/native-control-read-plan";

type AuthorityRow = {
  role: string;
  version: string | number;
  assignment_active: boolean;
  user_id: string;
  parent_user_id: string;
  expires_at: string;
  parent_expires_at: string;
  authenticated_at: string | number;
  absolute_expires_at: string | number;
  parent_authenticated_at: string | number;
  parent_absolute_expires_at: string | number;
  revoked: boolean;
  fresh_mfa: boolean;
};

export type PlatformCommercialActor = { userId: string; sessionId: string; assignmentId: string; role: string; roleRevision: number };
export type PlatformCommercialLease = { actor: PlatformCommercialActor; canManage: boolean; operation: "preview" | "apply"; assertCurrent(): Promise<{ userId: string }> };

export async function withPlatformCommercialAuthority<T>(db: PostgresDatabase, actor: PlatformCommercialActor,
  permission: "platform.commercial.read" | "platform.commercial.manage", freshMfa: boolean,
  run: (lease: PlatformCommercialLease) => Promise<T>, now = Date.now): Promise<T> {
  const client = await db.pool.connect();
  const control = async (kind: string) => {
    const plan = await planIdentityControlRead(kind, []);
    return executeNativeQuery<QueryResult<Record<string, unknown>>>(client, plan);
  };
  try {
    await control('pc_begin_read_committed');
    await control('pc_set_lock_timeout');
    await control('pc_lock_session_exclusive');
    let providerContextAvailable = true;
    await control('pc_savepoint_provider_context');
    try {
      await client.query("LOCK TABLE admin_provider_contexts IN SHARE MODE");
      await control('pc_release_savepoint_provider_context');
    } catch (error) {
      await control('pc_rollback_to_savepoint_provider_context');
      await control('pc_release_savepoint_provider_context');
      if ((error as {code?:string}).code !== '42P01') throw error;
      providerContextAvailable = false;
    }
    await client.query("LOCK TABLE platform_assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,\n      iam_revoked_sessions,iam_emergency_sessions,iam_mfa,iam_mfa_sessions,sso_session_bindings IN SHARE MODE");
    const bindingPlan = await planIdentityControlRead('pc_commercial_session_binding', [actor.sessionId]);
    const binding = (await executeNativeQuery<QueryResult<{ parent_session_id: string | null }>>(client, bindingPlan)).rows[0];
    if (!binding?.parent_session_id) throw new ApiError(401, "PRODUCT_SESSION_REQUIRED", "Sign in to Administration through ERPX Account.");
    await client.query("SELECT id FROM session WHERE id IN (SELECT jsonb_array_elements_text($1::jsonb)) ORDER BY id FOR SHARE", [JSON.stringify([actor.sessionId, binding.parent_session_id])]);
    const database = transactionDatabase(client);
    let active = true;
    let canManage = false;
    async function assertCurrent() {
      if (!active) throw new Error("PLATFORM_AUTHORITY_LEASE_CLOSED");
      const instant = now();
      const plan = await planIdentityControlRead('pc_commercial_current_authority', [actor.sessionId, actor.userId, actor.assignmentId, instant]);
      const row = (await executeNativeQuery<QueryResult<AuthorityRow>>(client, plan)).rows[0];
      if (!row || row.user_id !== actor.userId || row.parent_user_id !== actor.userId || row.revoked ||
        Date.parse(row.expires_at) <= instant || Date.parse(row.parent_expires_at) <= instant ||
        Number(row.absolute_expires_at) <= instant || Number(row.parent_absolute_expires_at) < Number(row.absolute_expires_at) ||
        Number(row.authenticated_at) > instant || Number(row.parent_absolute_expires_at) > Number(row.authenticated_at) + sessionLifetime ||
        Number(row.authenticated_at) !== Number(row.parent_authenticated_at))
        throw new ApiError(401, "SESSION_REVOKED", "Sign in again to continue.");
      if (!row.assignment_active || row.role !== actor.role) throw new ApiError(403, "PLATFORM_AUTHORITY_REQUIRED", "Your selected Platform assignment is unavailable.");
      if (providerContextAvailable) {
        const selection = await planIdentityControlRead('pc_commercial_provider_selection', [actor.sessionId]);
        const selected = (await executeNativeQuery<QueryResult<{ user_id: string; assignment_id: string }>>(client, selection)).rows[0];
        if (selected && (selected.user_id !== actor.userId || selected.assignment_id !== actor.assignmentId))
          throw new ApiError(409, 'PROVIDER_CONTEXT_CHANGED', 'Your selected Platform context changed. Reload and review before continuing.');
      }
      const role = await iamRole(database, "platform", actor.role);
      if (!role?.scopes.includes("platform")) throw new ApiError(403, "PLATFORM_AUTHORITY_REQUIRED", "Your selected role is not published for Platform scope.");
      const iam = await loadIamAuthority(database, "platform", actor.userId, actor.role, actor.sessionId);
      if (iam.roleRevision !== actor.roleRevision) throw new ApiError(409, "POLICY_CHANGED", "Your Platform policy changed. Refresh and review again.");
      if (!iam.permissions.includes(permission)) throw new ApiError(403, "PLATFORM_COMMERCIAL_REQUIRED", "Your Platform role does not grant this Commercial operation.");
      canManage = iam.permissions.includes("platform.commercial.manage");
      if (freshMfa && !row.fresh_mfa) throw new ApiError(403, "FRESH_MFA_REQUIRED", "Verify an authenticator code before applying a package migration.");
      return { userId: actor.userId };
    }
    try {
      await assertCurrent();
      const result = await run({ actor, canManage, operation: permission === "platform.commercial.manage" && freshMfa ? "apply" : "preview", assertCurrent });
      await control("pc_commit");
      return result;
    } finally { active = false; }
  } catch (error) {
    await control("pc_rollback").catch(() => {});
    if (["55P03", "40P01"].includes((error as { code?: string }).code ?? "")) throw new ApiError(409, "AUTHORITY_BUSY", "Access is changing. Refresh and review again.");
    throw error;
  } finally { client.release(); }
}
