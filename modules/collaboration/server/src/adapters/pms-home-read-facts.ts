import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { nativeOwnerReadAll } from "./native-owner-read";
export function readablePmsHomePosts(db: SqlDatabase, actor: WorkContext, loadedIds: string[], now: number) {
    return nativeOwnerReadAll<{
        id: string;
    }>(db, actor.companyId, 'pms_home_readable_posts', [...loadedIds, actor.companyId, actor.branchId, actor.branchId, actor.userId, now, now, actor.assignmentId]);
}
