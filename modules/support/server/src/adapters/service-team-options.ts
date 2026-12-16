import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { ServiceTeam } from "@erpx/support-server/domain/service-teams";
import { serviceOwner } from "@erpx/support-server/adapters/service-access";
import { companyMembers } from "@erpx/organization-server/public/member-directory";
import { createServiceTeamOptions } from "@erpx/support-server/application/service-team-options";
import {
  nativeSupportReadAll,
} from "@erpx/support-server/adapters/native-support-read";

/** Owner-native service-team option reads. The owner-local statements and the
 * closed Organization node projection are planned by the Support `command-plan`
 * and executed on the caller's open unit; this module carries no SQL. */
export async function serviceTeamOptions(db: SqlDatabase, actor: WorkContext) {
    return createServiceTeamOptions({ owner: actor => serviceOwner(db, actor), nodes: async (actor) => (await nativeSupportReadAll<{
            id: string;
            kind: string;
            display_name: string;
            branch_id: string | null;
        }>(
            "support_rd_service_team_option_nodes",
            [actor.companyId, actor.branchId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId],
            db,
        )).results, teams: async (actor) => (await nativeSupportReadAll<ServiceTeam>(
            "support_rd_service_team_options", [actor.companyId], db,
        )).results, members: companyMembers,
        history: async (actor, team) => (await nativeSupportReadAll<{
            version: number;
            configuration_json: string;
            actor_id: string;
            created_at: number;
        }>("support_rd_service_team_option_history", [actor.companyId, team.id], db)).results,
        handlers: async (actor, team) => (await nativeSupportReadAll<{
            user_id: string;
            responsibility: "lead" | "member";
        }>("support_rd_service_team_option_handlers", [team.id, actor.companyId], db)).results,
        coverage: async (actor, team) => (await nativeSupportReadAll<{
            category: string;
            scope_kind: "holding" | "branch" | "department";
            scope_node_id: string;
        }>("support_rd_service_team_option_coverage", [team.id, actor.companyId], db)).results,
    })(actor);
}
