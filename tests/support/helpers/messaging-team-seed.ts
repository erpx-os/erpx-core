import { isTransactionalSqlDatabase, type SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";

export async function seedMessagingTeam(
  database: SqlDatabase,
  actor: Pick<WorkContext, "companyId" | "userId">,
  input: { name: string; members: readonly string[] },
  key: string,
): Promise<{ id: string; roomId: string }> {
  if (!isTransactionalSqlDatabase(database))
    throw new Error("Messaging team fixtures require a transactional database.");

  const id = `team-${key}`;
  const roomId = `general-${key}`;
  const members = [...new Set([actor.userId, ...input.members])];
  const now = Date.now();

  await database.transaction(async (tx) => {
    await tx.batch([
      tx.prepare(
        "INSERT INTO messaging_teams(id,company_id,name,owner_id,created_at) VALUES(?,?,?,?,?)",
      ).bind(id, actor.companyId, input.name, actor.userId, now),
      ...members.map((userId) => tx.prepare(
        "INSERT INTO messaging_team_members(team_id,user_id) VALUES(?,?)",
      ).bind(id, userId)),
      tx.prepare(
        "INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,team_id,private,created_at) VALUES(?,?,'channel','General',?,?,false,?)",
      ).bind(roomId, actor.companyId, actor.userId, id, now),
    ]);
  });

  return { id, roomId };
}
