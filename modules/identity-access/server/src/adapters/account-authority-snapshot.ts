import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { RoleRevision } from "@erpx/platform-contracts/iam";
import type { WorkspaceGrantFact } from '@erpx/identity-access-server/domain/authorization';
import type { ConnectionRow } from '@erpx/identity-access-server/domain/directories';
import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
type AccountAuthoritySnapshot = {
    revoked: boolean;
    stale: ConnectionRow | null;
    rows: WorkspaceGrantFact[];
    roles: Map<string,RoleRevision>;
};
/** Invocation-local authoritative gate, grants and published-role snapshot. */
export async function accountAuthoritySnapshot(write: SqlDatabase, companyId: string, userId: string, now: number, sessionId?: string): Promise<AccountAuthoritySnapshot> {
    const facts=await executeNativeFirst<{revoked:boolean;stale:ConnectionRow|string|null;grants:WorkspaceGrantFact[]|string;roles:RoleRevision[]|string}>(write, await planIdentityControlRead('pc_account_authority_snapshot', [companyId,userId,now,sessionId??null,Date.now()-300000]));
    if(!facts)throw new ApiError(500,'ACCOUNT_ACCESS_UNAVAILABLE','Unable to read current account access.');
    const rows=typeof facts.grants==='string'?JSON.parse(facts.grants) as WorkspaceGrantFact[]:facts.grants;
    const definitions=typeof facts.roles==='string'?JSON.parse(facts.roles) as RoleRevision[]:facts.roles;
    const roles=new Map<string,RoleRevision>();
    for(const role of definitions)if(!roles.has(role.id))roles.set(role.id,role);
    const stale=typeof facts.stale==='string'?JSON.parse(facts.stale) as ConnectionRow:facts.stale;
    return {revoked:facts.revoked,stale,rows,roles};
}
