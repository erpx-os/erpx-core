import 'server-only';
import {headers} from 'next/headers';
import {createIamServiceReads} from '@erpx/identity-access-server/application/iam-service-reads';
import {identityServicePeopleScope} from '@erpx/people-payroll-server/public/iam-subject-facts';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {runtimeEnv} from '@erpx/platform-runtime-server/public/runtime';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import { executeNativeAll, executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityControlRead} from './native-control-read-plan';
import {type IamActor,iamPermission} from '@erpx/identity-access-server/domain/iam-actor';
import {createAssertCompanyScope} from '@erpx/identity-access-server/application/iam-context';
const assertCompanyScope=createAssertCompanyScope({error:(...args)=>new ApiError(...args)});
const iamJsonField = (row: Record<string, unknown>, key: string): Record<string, unknown> => typeof row[key] === "string" ? { ...row, [key]: JSON.parse(row[key] as string) } : row;
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {nativeDirectoryConfig,nativeRole,nativeRoleIds} from './native-lane-11/client';
import {nativeSessionList} from '@erpx/identity-access-server/public/native-session-list';
export async function iamAuditHistory(db: PostgresDatabase, actor: IamActor, search: string, cursor?: string) { return readService(db).iamAuditHistory(actor, search, cursor); }
export async function iamOverview(db: PostgresDatabase, actor: IamActor, self = false) { return readService(db).iamOverview(actor, self); }
function readService(database: PostgresDatabase) {
    let environment: Awaited<ReturnType<typeof runtimeEnv>>;
    const control = async () => environment ??= await runtimeEnv();
    // Published role catalog reads are owned by the native lane 11 axum
    // service. These ports are strict transports: no SQL and no fallback.
    return createIamServiceReads({ error: (...args) => new ApiError(...args), now: Date.now, companyScope: assertCompanyScope, authorize: requirePermission, readyControl: async () => { await control(); }, roleIds: async (companyId) => (await nativeRoleIds(undefined, companyId)).map(id => ({id})), role: async (companyId, id) => nativeRole(undefined, id, companyId), auditPage: async (actor, needle, after) => (await executeNativeAll<Record<string, unknown>>(database, await planIdentityControlRead('pc_iam_audit_feed', [actor.companyId, needle, needle, needle, after?.createdAt ?? null, after?.createdAt ?? null, after?.createdAt ?? null, after?.id ?? null]))).results.map(r => iamJsonField(r, "evidence")), assignments: async (actor, self) => {
            const kind = actor.platform ? 'pc_iam_assignments_platform' : actor.scopeKind === "holding" ? 'pc_iam_assignments_company' : 'pc_iam_assignments_scoped';
            const values = actor.platform
                ? [actor.companyId, self ? actor.userId : null, self ? actor.userId : null]
                : actor.scopeKind === "holding"
                    ? [actor.companyId, actor.companyId, self ? actor.userId : null, self ? actor.userId : null]
                    : [actor.companyId, actor.companyId, self ? actor.userId : null, self ? actor.userId : null, actor.scopeNodeId, actor.scopeNodeId, actor.companyId];
            return (await executeNativeAll(database, await planIdentityControlRead(kind, values))).results;
        },
        people: async (actor) =>
            (await identityServicePeopleScope<{
                id: string;
                user_id: string | null;
                legal_name: string;
            }>(database, actor.companyId, actor.scopeKind === "holding", actor.scopeNodeId as string)).results,
        nodes: async (actor) => (await executeNativeAll(database, await planIdentityControlRead('pc_iam_service_nodes', [actor.companyId, actor.scopeKind === "holding" ? 1 : 0, actor.scopeNodeId, actor.scopeNodeId]))).results,
        migrations: async (actor) => {
            const plan = await planIdentityControlRead('pc_iam_migrations_page', [actor.companyId]);
            return (await executeNativeAll(database, plan)).results.map(r => iamJsonField(r, "users_json"));
        },
        users: async (ids) => {
            const env = await control();
            return (await executeNativeAll<{
                id: string;
                name: string;
                email: string;
            }>(env.CONTROL_DB, await planIdentityControlRead('pc_user_id_name_email_json', [JSON.stringify(ids)]))).results;
        },
        mfaStatus: async (actor) => {
            const env = await control();
            const plan = await planIdentityControlRead('pc_mfa_enabled',[actor.userId]);
            return await executeNativeFirst<{
                enabled: boolean;
            }>(env.CONTROL_DB, plan);
        },
        campaigns: async (actor) => { return (await executeNativeAll<Record<string, unknown>>(database, await planIdentityControlRead('pc_review_campaign_page', [actor.companyId]))).results; },
        campaignItems: async (actor, accessReviewCampaigns) => { return (await executeNativeAll<Record<string, unknown>>(database, await planIdentityControlRead('pc_campaign_items_json', [actor.companyId, JSON.stringify(accessReviewCampaigns.map(c => String(c.id)))]))).results; },
        // Owned by the native lane 45 axum service. Strict transport only:
        // no SQL, no TypeScript fallback; a missing or failed native read throws.
        sessions: async (actor) => {
            let incoming: Pick<Headers, 'get'> | undefined;
            try { incoming = await headers(); }
            catch { /* no request scope: the actor's holding selects the target */ }
            return nativeSessionList(actor, incoming);
        },
        // Directory configuration rows are owned by the native lane 11 axum
        // service. This port is a strict transport only: no SQL and no fallback.
        connections: async (actor, canManageDirectory) =>
            nativeDirectoryConfig(undefined, "connections", canManageDirectory, actor.companyId),
        groups: async (actor) =>
            nativeDirectoryConfig(undefined, "groups", false, actor.companyId),
        previews: async (actor) =>
            nativeDirectoryConfig(undefined, "previews", false, actor.companyId),
        mappings: async (actor) => ["holding", "platform"].includes(actor.scopeKind)
            ? (await executeNativeAll(database, await planIdentityControlRead('pc_iam_mappings_all', [actor.companyId]))).results
            : (await executeNativeAll(database, await planIdentityControlRead('pc_iam_mappings_scoped', [actor.companyId, actor.scopeNodeId, actor.scopeNodeId, actor.companyId]))).results,
        identities: async (actor) =>
            nativeDirectoryConfig(undefined, "identities", false, actor.companyId),
        reviews: async (actor) => {
            const mayReview = hasPermission(actor, iamPermission(actor, "iam.review"));
            const scopeFlag = mayReview && ["holding", "platform"].includes(actor.scopeKind) ? 1 : 0;
            const kind = actor.platform ? 'pc_iam_reviews_platform' : 'pc_iam_reviews_scoped';
            return (await executeNativeAll(database, await planIdentityControlRead(kind, [actor.companyId, scopeFlag, actor.userId, mayReview ? 1 : 0, actor.scopeNodeId, actor.companyId, actor.scopeNodeId]))).results.map(r => iamJsonField(r, "payload"));
        },
        recentAudit: async (actor) => {
            const plan = await planIdentityControlRead('pc_iam_recent_audit', [actor.companyId]);
            return (await executeNativeAll(database, plan)).results.map(r => iamJsonField(r, "evidence"));
        },
        active: async (r, now) => {
            const plan = await planIdentityControlRead('pc_assignment_active_probe', [r.id, now]);
            return await executeNativeFirst<{
                active: boolean;
            }>(database, plan);
        } });
}
