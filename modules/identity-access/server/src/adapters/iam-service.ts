import { nativeIdentityWrite } from '@erpx/identity-access-server/public/native-identity-write';
import { executeNativeQuery, nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead } from "./native-control-read-plan";
import { grantTransaction } from '@erpx/identity-access-server/adapters/iam-grant-transaction';
import {preparePeopleLifecycleIamReview} from "@erpx/people-payroll-server/public/iam-purchases";
import { createIamServiceCommands, type IamServiceTransaction } from '@erpx/identity-access-server/application/iam-service-commands';
const extensionClients = new WeakMap<IamServiceTransaction, PoolClient>();
import "server-only";
import { z } from "zod";
import type { PoolClient, QueryResult } from "pg";
import { iamCommand } from "@erpx/identity-access-server/public/iam-transactions";
import { type IamActor, iamPermission, assertCompanyScope } from "@erpx/identity-access-server/public/iam-context";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { requireFreshMfa } from "@erpx/identity-access-server/public/iam-mfa";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { runtimeEnv } from "@erpx/platform-runtime-server/public/runtime";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
export { roleInput, grantInput, reviewInput } from '@erpx/identity-access-server/domain/iam-service';
import { grantInput, reviewInput } from '@erpx/identity-access-server/domain/iam-service';
import type { IamAssignmentFact, IamReviewFact, IamRoleFact } from '@erpx/identity-access-server/domain/iam-service';

const iamJsonField = (row: Record<string, unknown>, key: string): Record<string, unknown> => typeof row[key] === "string" ? { ...row, [key]: JSON.parse(row[key] as string) } : row;
async function review(client: PoolClient, actor: IamActor, kind: string, payload: unknown, reason: string) { return serviceCommands().review(serviceTransaction(client, actor), actor, kind, payload, reason); }
export async function grantIamAccess(db: PostgresDatabase, actor: IamActor, input: z.infer<typeof grantInput>, key: string) { return serviceCommands(db).grantIamAccess(actor, input, key); }
export async function revokeIamAssignment(db: PostgresDatabase, actor: IamActor, id: string, version: number, reason: string, key: string) { return serviceCommands(db).revokeIamAssignment(actor, id, version, reason, key); }
export async function decideIamReview(db: PostgresDatabase, actor: IamActor, id: string, input: z.infer<typeof reviewInput>, key: string, applyExtension?: (c: PoolClient, kind: string, payload: Record<string, unknown>) => Promise<void>, rejectExtension?: (c: PoolClient, kind: string, payload: Record<string, unknown>) => Promise<void>) { return serviceCommands(db,c=>preparePeopleLifecycleIamReview(c,actor,id,input.decision,key)).decideIamReview(actor, id, input, key, applyExtension ? async (tx, kind, payload) => applyExtension(extensionClients.get(tx)!, kind, payload) : undefined, rejectExtension ? async (tx, kind, payload) => rejectExtension(extensionClients.get(tx)!, kind, payload) : undefined); }
export { review as proposeIamReview };
function serviceTransaction(c: PoolClient, actor: IamActor): IamServiceTransaction {
    return { ...grantTransaction(c, actor),
insertIndependentReview: async (facts) => {
            const { id, kind, payload, observedNow, reason } = facts;
            return void await executeNativeQuery(c, await planIdentityControlRead('pc_iam_review_insert', [
                id,
                actor.companyId,
                kind,
                JSON.stringify({
                    ...(payload as Record<string, unknown>),
                    authorizingAssignmentId: actor.assignmentId,
                }),
                actor.userId,
                actor.iam?.personId ?? actor.userId,
                observedNow,
                reason,
            ]));
        },
lockRevokedAssignment: async (facts) => {
            const { id } = facts;
            const plan = await planIdentityControlRead(actor.platform ? "pc_assignment_lock_platform" : "pc_assignment_lock_company", actor.platform ? [id] : [id, actor.companyId]);
            return (await executeNativeQuery<QueryResult<IamAssignmentFact>>(c, plan)).rows[0] ?? null;
        },
revokeSamePerson: async (facts) => {
            const { row } = facts;
            const plan = await planIdentityControlRead("pc_same_person_query", [
                row.user_id,
                actor.userId,
                actor.companyId,
            ]);
            return (await executeNativeQuery<QueryResult<{ same?: boolean; ok?: boolean; allowed?: boolean; active?: boolean }>>(c, plan)).rows[0]!;
        },
revokeRecoveryMember: async (facts) => {
            const { row } = facts;
            const plan = await planIdentityControlRead("pc_emergency_member_pair", [actor.companyId, row.user_id]);
            return (await executeNativeQuery<QueryResult<Record<string, unknown>>>(c, plan)).rowCount;
        },
otherRecoveryAdministrators: async (facts) => {
            const { row, observedNow } = facts;
            const plan = await planIdentityControlRead(actor.platform ? "pc_recovery_admin_platform" : "pc_recovery_admin_company", [
                actor.companyId,
                row.user_id,
                actor.platform ? "platform_admin" : "holding_owner",
                observedNow,
            ]);
            return (await executeNativeQuery<QueryResult<Record<string, unknown>>>(c, plan)).rowCount;
        },
otherAdministrators: async (facts) => {
            const { row, observedNow } = facts;
            const plan = await planIdentityControlRead(actor.platform ? "pc_admin_lock_platform" : "pc_admin_lock_company", actor.platform
                ? [row.role, row.user_id, observedNow]
                : [row.role, row.user_id, observedNow, actor.companyId]);
            return (await executeNativeQuery<QueryResult<{ id: string }>>(c, plan)).rows;
        },
revokeAssignment: async (facts) => {
            const { observedNow, id } = facts;
            const plan = await planIdentityControlRead(actor.platform ? "pc_revoke_assignment_platform" : "pc_revoke_assignment_company", [observedNow, id]);
            return void await executeNativeQuery<QueryResult<Record<string, unknown>>>(c, plan);
        },
clearRevokedWorkSelection: async (facts) => {
            const { id } = facts;
            return void await nativeIdentityWrite("w_c776f688394b", [actor.companyId, id]);
        },
lockIndependentReview: async (facts) => {
            const { id } = facts;
            const plan = await planIdentityControlRead("pc_independent_review_lock", [id, actor.companyId]);
            const row = (await executeNativeQuery<QueryResult<IamReviewFact>>(c, plan)).rows[0] ?? null;
            return row ? iamJsonField(row as unknown as Record<string, unknown>, "payload") as unknown as IamReviewFact : null;
        },
independentSamePerson: async (facts) => {
            const { r } = facts;
            const plan = await planIdentityControlRead("pc_same_person_query", [
                r.created_by,
                actor.userId,
                actor.companyId,
            ]);
            return (await executeNativeQuery<QueryResult<{ same?: boolean; ok?: boolean; allowed?: boolean; active?: boolean }>>(c, plan)).rows[0]!;
        },
branchCoversReview: async (facts) => {
            const { p } = facts;
            const plan=await planIdentityControlRead("pc_branch_covers_review",[p.scopeNodeId,actor.companyId,actor.scopeNodeId]);return (await executeNativeQuery<QueryResult<Record<string,unknown>>>(c,plan)).rowCount;
        },
proposerCurrentAuthority: async (facts) => {
            const { p, r, observedNow } = facts;
            const plan = await planIdentityControlRead(actor.platform ? "pc_proposer_authority_platform" : "pc_proposer_authority_company", [
                p.authorizingAssignmentId,
                actor.companyId,
                r.created_by,
                observedNow,
            ]);
            const row = (await executeNativeQuery<QueryResult<IamRoleFact>>(c, plan)).rows[0] ?? null;
            return row ? iamJsonField(row as unknown as Record<string, unknown>, "grantable_json") as unknown as IamRoleFact : null;
        },
proposerHasPermission: async (facts) => {
            const { original, required } = facts;
            const plan = await planIdentityControlRead("pc_role_allows_allowed", [
                original.role,
                actor.companyId,
                iamPermission(actor, required),
            ]);
            return (await executeNativeQuery<QueryResult<{ same?: boolean; ok?: boolean; allowed?: boolean; active?: boolean }>>(c, plan)).rows[0]!;
        },
reviewerAffectedByRole: async (facts) => {
            const { p, observedNow } = facts;
            const plan = await planIdentityControlRead(actor.platform ? "pc_reviewer_affected_platform" : "pc_reviewer_affected_company", [p.id, observedNow, actor.userId, actor.companyId]);
            return (await executeNativeQuery<QueryResult<Record<string, unknown>>>(c, plan)).rowCount;
        },
lockRolePublication: async (facts) => {
            const { p } = facts;
            const plan = await planIdentityControlRead("pc_role_lock", [actor.companyId, p.id]);
            return (await executeNativeQuery<QueryResult<IamRoleFact>>(c, plan)).rows[0] ?? null;
        },
publishRoleRevision: async (facts) => {
            const { p } = facts;
            return void await nativeIdentityWrite("w_f8fd74c3cf17", [p.revision, p.name, actor.companyId, p.id]);
        },
invalidateRoleAssignments: async (facts) => {
            const { p } = facts;
            const plan = await planIdentityControlRead(actor.platform ? "pc_invalidate_role_platform" : "pc_invalidate_role_company", actor.platform ? [p.id] : [p.id, actor.companyId]);
            return void await executeNativeQuery<QueryResult<Record<string, unknown>>>(c, plan);
        },
clearPublishedWorkSelections: async (facts) => {
            const { p } = facts;
            return void await executeNativeQuery(c, await planIdentityControlRead('pc_iam_clear_published_work_selections', [actor.companyId, p.id]));
        },
recordIndependentDecision: async (facts) => {
            const { input, observedNow, id } = facts;
            return void await nativeIdentityWrite("w_4d2ef3dd1ce6", [
                input.decision === "approve" ? "approved" : "rejected",
                actor.userId,
                observedNow,
                `\nReview: ${input.reason}`,
                id,
            ]);
        }};
}
function serviceCommands(db?: PostgresDatabase,prepareOwner?:import("@erpx/identity-access-server/public/iam-transactions").IamOwnerPreparation) {
    return createIamServiceCommands({ error: (...args) => new ApiError(...args), now: Date.now, id: () => crypto.randomUUID(), companyScope: assertCompanyScope, authorize: requirePermission, fresh: requireFreshMfa, userExists: async (userId) => { const env = await runtimeEnv(); const plan = await planIdentityControlRead("pc_user_id_attribute", [userId]); return !!await nativeStatement(env.CONTROL_DB, plan).first(); }, command: async (actor, key, operation, payload, permission, run) => iamCommand(db!, actor, key, operation, payload, permission, async (c) => {
            const tx = serviceTransaction(c, actor);
            extensionClients.set(tx, c);
            try {
                return await run(tx);
            }
            finally {
                extensionClients.delete(tx);
            }
        },prepareOwner) });
}
