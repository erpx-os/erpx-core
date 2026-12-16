import "server-only";
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

/** Identity owns assignment validity and access scope, including its historical HR view. */
export async function companyDirectoryMemberIds(db: SqlDatabase, input: { companyId: string; branchId: string | null; includeInactive: boolean }, now: number): Promise<string[]> {
  const members = (await executeNativeAll<{ user_id: string }>(db, await planIdentityControlRead('pc_member_directory_member_ids', [input.companyId, now, now, input.includeInactive ? 1 : 0, input.branchId, input.branchId]))).results;
  return members.map(member => member.user_id);
}

/** A caller must supply only the account identifiers visible in its owner query. */
export async function directoryAccounts(control: SqlDatabase, ids: string[]): Promise<{ id: string; name: string; email: string }[]> {
  if (!ids.length) return [];
  return (await executeNativeAll<{ id: string; name: string; email: string }>(control, await planIdentityControlRead('pc_user_id_name_email_json', [JSON.stringify(ids)]))).results;
}
