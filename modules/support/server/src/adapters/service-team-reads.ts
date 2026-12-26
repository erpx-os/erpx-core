import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { RecordScope } from '@erpx/operations-server/public/staff-policy';
import type { ServiceTeam } from '@erpx/support-server/domain/service-teams';
import { serviceMember } from '@erpx/support-server/adapters/service-access';
import { createServiceTeamHandlers, createResolveServiceTeam, type ServiceTeamActor } from '@erpx/support-server/application/service-teams';
import { nativeSupportReadAll } from './native-support-read';
function nativeServiceTeamHandlers(db: SqlDatabase) {
    return createServiceTeamHandlers({ members: async (scope, teamId) => (await nativeSupportReadAll<{
            user_id: string;
            responsibility: "lead" | "member";
            name: string;
        }>(
            'support_rd_service_team_members_named',
            [teamId, scope.company_id],
            db,
        )).results,
        principals: async (companyId, ids, actor?: ServiceTeamActor) => (await import("@erpx/identity-access-server/public/iam-person")).currentPersonPrincipals(db, companyId, ids, actor?.holdingId && actor.holdingSlug ? { holdingId: actor.holdingId, holdingSlug: actor.holdingSlug, companyId: actor.companyId, userId: actor.userId } : undefined), member: (scope, userId) => serviceMember(db, scope, userId) });
}
export async function teamHandlers(db: SqlDatabase, scope: RecordScope, teamId: string | null, actor?: ServiceTeamActor) { return nativeServiceTeamHandlers(db)(scope, teamId, actor); }
export async function resolveServiceTeam(db: SqlDatabase, scope: RecordScope, category: string, actor?: ServiceTeamActor) {
    return createResolveServiceTeam({ teams: async (scope, category) =>
        (await nativeSupportReadAll<ServiceTeam & { scope_kind: string; scope_node_id: string }>(
            'support_rd_service_team_coverage',
            [scope.company_id, category, scope.company_id, scope.branch_id, scope.department_id],
            db,
        )).results, handlers: (scope, id, actor?: ServiceTeamActor) => teamHandlers(db, scope, id, actor) })(scope, category, actor);
}
