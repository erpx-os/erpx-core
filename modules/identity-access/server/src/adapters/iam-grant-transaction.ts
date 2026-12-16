import 'server-only';
import { nativeIdentityWrite } from '@erpx/identity-access-server/public/native-identity-write';
import { executeNativeQuery } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityControlRead} from './native-control-read-plan';
import type {PoolClient, QueryResult} from 'pg';
import type {IamActor} from '@erpx/identity-access-server/domain/iam-actor';
import type {IamGrantTransaction} from '@erpx/identity-access-server/application/iam-grants';
import type {IamAssignmentFact, IamMemberFact, IamRoleFact, IamScopeNodeFact} from '@erpx/identity-access-server/domain/iam-service';
const iamJsonField = (row: Record<string, unknown>, key: string): Record<string, unknown> => typeof row[key] === "string" ? { ...row, [key]: JSON.parse(row[key] as string) } : row;
const iamJsonFields = (row: Record<string, unknown>, keys: readonly string[]): Record<string, unknown> => keys.reduce<Record<string, unknown>>((r, key) => iamJsonField(r, key), row);
export function grantTransaction(c: PoolClient, actor: IamActor): IamGrantTransaction {
return {grantSamePerson: async (facts) => {
            const { input } = facts;
            const plan = await planIdentityControlRead('pc_same_person_query', [
                input.userId,
                actor.userId,
                actor.companyId,
            ]);
            return (await executeNativeQuery<QueryResult<{ same?: boolean; ok?: boolean; allowed?: boolean; active?: boolean }>>(c, plan)).rows[0]!;
        },
lockGrantParent: async (facts) => { const { parentId } = facts; const plan = await planIdentityControlRead(actor.platform ? 'pc_grant_parent_lock_platform' : 'pc_grant_parent_lock_company', [parentId]); return (await executeNativeQuery<QueryResult<IamAssignmentFact>>(c, plan)).rows[0] ?? null; },
grantParentActive: async (facts) => {
            const { parentId, observedNow } = facts;
            const plan = await planIdentityControlRead('pc_assignment_active_query', [
                parentId,
                observedNow,
            ]);
            return (await executeNativeQuery<QueryResult<{ same?: boolean; ok?: boolean; allowed?: boolean; active?: boolean }>>(c, plan)).rows[0]!;
        },
grantReviewerExpiry: async (facts) => {
            const {} = facts;
            const plan = await planIdentityControlRead(actor.platform ? 'pc_grant_reviewer_expiry_platform' : 'pc_grant_reviewer_expiry_company', [
                actor.assignmentId,
            ]);
            return (await executeNativeQuery<QueryResult<{ valid_until: number }>>(c, plan)).rows[0] ?? null;
        },
grantParentPermissions: async (facts) => {
            const { parent } = facts;
            const plan = await planIdentityControlRead('pc_grant_parent_grantable', [parent.role, actor.companyId]);
            const row = (await executeNativeQuery<QueryResult<{grantable_json: string[]}>>(c, plan)).rows[0] ?? null;
            return row ? iamJsonField(row as Record<string, unknown>, "grantable_json") as {grantable_json: string[]} : null;
        },
grantTargetMember: async (facts) => {
            const { input } = facts;
            const plan = await planIdentityControlRead('pc_grant_target_member', [actor.companyId, input.userId]);
            return (await executeNativeQuery<QueryResult<IamMemberFact>>(c, plan)).rows[0] ?? null;
        },
grantPublishedRole: async (facts) => {
            const { input } = facts;
            const plan = await planIdentityControlRead('pc_published_role_grant', [actor.companyId, input.roleId]);
            const row = (await executeNativeQuery<QueryResult<IamRoleFact>>(c, plan)).rows[0] ?? null;
            return row ? iamJsonFields(row as unknown as Record<string, unknown>, ["permissions_json", "grantable_json", "scopes_json"]) as unknown as IamRoleFact : null;
        },
grantScopeNode: async (facts) => {
            const { input } = facts;
            const plan=await planIdentityControlRead('pc_grant_scope_node',[input.scopeNodeId,actor.companyId,input.scopeKind]);return (await executeNativeQuery<QueryResult<IamScopeNodeFact>>(c, plan)).rows[0] ?? null;
        },
grantModulePermissions: async (facts) => {
            const { input } = facts;
            const plan = await planIdentityControlRead('pc_grant_module_permissions', [input.roleId, actor.companyId]);
            return (await executeNativeQuery<QueryResult<{permissions_json: string[]}>>(c, plan)).rows.map(r => iamJsonField(r as Record<string, unknown>, "permissions_json") as {permissions_json: string[]});
        },
insertPlatformGrant: async (facts) => {
            const { id, input, modules, observedNow, parentId, source, sourceId } = facts;
            return void await nativeIdentityWrite("w_4c188dafc6ad", [
                id,
                input.userId,
                input.roleId,
                JSON.stringify(modules),
                observedNow,
                input.validUntil,
                parentId,
                source,
                sourceId,
            ]);
        },
insertCompanyGrant: async (facts) => {
            const { id, input, modules, observedNow, parentId, source, sourceId } = facts;
            return void await nativeIdentityWrite("w_iam_grant_insert_nodes", [
                id,
                input.userId,
                input.roleId,
                JSON.stringify(modules),
                actor.companyId,
                input.scopeNodeId,
                observedNow,
                input.validUntil,
                input.scopeKind,
                parentId,
                source,
                sourceId,
            ]);
        }};
}
