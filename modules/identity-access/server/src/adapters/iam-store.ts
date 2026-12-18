import {identitySnapshotSources as peoplepayrollSnapshotSources} from '@erpx/people-payroll-server/public/identity-snapshot-sources';
import {identityVerifiedContextProjections as organizationFinalOwnerProjections} from "@erpx/organization-server/public/identity-access-verified-context-projections";
const peoplepayrollSources=peoplepayrollSnapshotSources();
const organizationFinalSources=organizationFinalOwnerProjections();
import { createIamAuthority, type IamAuthorityMember } from "@erpx/identity-access-server/application/authority";
import { executeNativeAll, executeNativeFirst } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead, planIdentityGuard, planIdentityStatement } from "./native-control-read-plan";
import "server-only";
import type { PermissionActor, RoleRevision } from "@erpx/platform-contracts/iam";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
const iamJsonList = (value: string[] | string): string[] => typeof value === "string" ? JSON.parse(value) : value;
export async function iamRole(db: SqlDatabase, companyId: string, id: string): Promise<RoleRevision | null> {
    const r = await executeNativeFirst<{
        id: string;
        name: string;
        company_id: string;
        published_revision: number;
        built_in: boolean;
        permissions_json: string[] | string;
        grantable_json: string[] | string;
        scopes_json: string[] | string;
        status: string;
    }>(db, await planIdentityControlRead('pc_iam_published_role', [companyId, id]));
    return r
        ? {
            id: r.id,
            name: r.name,
            companyId: r.company_id,
            revision: r.published_revision,
            builtIn: r.built_in,
            permissions: iamJsonList(r.permissions_json),
            grantablePermissions: iamJsonList(r.grantable_json),
            scopes: iamJsonList(r.scopes_json),
            status: r.status,
        }
        : null;
}
/** Published definitions for a set of assignments, read afresh for this request. */
export async function iamRoles(db: SqlDatabase, companyId: string, ids: readonly string[]): Promise<Map<string, RoleRevision>> {
    const unique = [...new Set(ids)];
    if (!unique.length)
        return new Map();
    const rows = (await executeNativeAll<{
        id: string;
        name: string;
        company_id: string;
        published_revision: number;
        built_in: boolean;
        status: string;
        permissions_json: string[] | string;
        grantable_json: string[] | string;
        scopes_json: string[] | string;
    }>(db, await planIdentityControlRead('pc_iam_roles_json', [companyId, JSON.stringify(unique)]))).results;
    const roles = new Map<string, RoleRevision>();
    for (const r of rows)
        if (!roles.has(r.id))
            roles.set(r.id, {
                id: r.id, name: r.name, companyId: r.company_id, revision: r.published_revision, builtIn: r.built_in,
                permissions: iamJsonList(r.permissions_json), grantablePermissions: iamJsonList(r.grantable_json), scopes: iamJsonList(r.scopes_json), status: r.status,
            });
    return roles;
}
async function readIamAuthorityFacts(db: SqlDatabase, companyId: string, userId: string, roleId: string, sessionId?: string) {
    // One authoritative snapshot per invocation, never reused across requests or transactions.
    // Keep policy decisions in the application service and mutation guards in the write transaction.
    // PostgreSQL resolves every referenced relation before evaluating CASE.
    // Control has no Holding HR projections; omit those relations for Platform.
    const row = await planIdentityStatement(db, companyId === 'platform' ? 'pc_iam_authority_platform' : 'pc_iam_authority_company', [companyId, userId, roleId, sessionId ?? null, Date.now()]).first<{
            role: RoleRevision | string | null;
            member: IamAuthorityMember | string | null;
            person_id: string | null;
            aliases: string[] | string;
            emergency: { expires_at: number } | null | string;
            hr_appointment: { version: number } | null | string;
        }>();
    if (!row)
        throw new ApiError(500, 'IAM_AUTHORITY_UNAVAILABLE', 'Unable to read current authority.');
    // The legacy SQL driver serializes JSON columns; decode only these declared facts.
    const decode = <T>(value: T | string): T => typeof value === 'string' ? JSON.parse(value) as T : value;
    const facts = {
        role: decode<RoleRevision | null>(row.role),
        member: decode<IamAuthorityMember | null>(row.member),
        person_id: row.person_id,
        aliases: decode<string[]>(row.aliases),
        emergency: decode<{ expires_at: number } | null>(row.emergency),
        hr_appointment: decode<{ version: number } | null>(row.hr_appointment),
    };
    return facts;
}
export async function loadIamAuthority(db: SqlDatabase, companyId: string, userId: string, roleId: string, sessionId?: string): Promise<NonNullable<PermissionActor['iam']>> {
    const facts = await readIamAuthorityFacts(db, companyId, userId, roleId, sessionId);
    return createIamAuthority({
        role: async () => facts.role,
        member: async () => facts.member,
        person: async () => facts.person_id,
        aliases: async () => facts.aliases,
        emergency: async (_companyId, _userId, _sessionId, now) =>
            facts.emergency && Number(facts.emergency.expires_at) > now ? facts.emergency : null,
        hrAppointment: async () => facts.hr_appointment,
        now: Date.now,
        error: (status, code, message) => new ApiError(status, code, message),
    })(companyId, userId, roleId, sessionId);
}
/** Rechecked in the same transaction as the business mutation. */
export function iamMutationGuards(db: SqlDatabase, actor: PermissionActor & {
    userId: string;
    assignmentId: string;
    companyId: string;
    authority?: {
        sessionId: string;
    };
}, key: string): SqlStatement[] {
    const iam = actor.iam;
    return [
        planIdentityGuard(db, actor.companyId, key, "iam-current-authority", 'pc_iam_current_authority_guard', [actor.authority?.sessionId ?? null,actor.companyId,actor.userId,iam?.queuedAssignmentVersion ?? null,actor.assignmentId,iam?.queuedAssignmentVersion ?? null,actor.assignmentId,actor.companyId,actor.userId,iam?.identityVersion ?? null,iam?.identityVersion ?? null,iam?.emergencyUntil ?? null,iam?.emergencyUntil ?? null,iam?.identityVersion ?? null,actor.companyId,actor.userId,iam?.identityVersion ?? null,actor.role,actor.companyId,iam?.roleRevision ?? null,iam?.roleRevision ?? null],{userId:actor.userId,assignmentId:actor.assignmentId}),
        ...(iam?.hrAppointmentVersion === undefined ? [] : [planIdentityGuard(db, actor.companyId, key, "hr-appointment-current", 'pc_hr_appointment_guard', [actor.companyId,actor.companyId,iam.hrAppointmentVersion,actor.userId],{userId:actor.userId,assignmentId:actor.assignmentId})]),
    ];
}
