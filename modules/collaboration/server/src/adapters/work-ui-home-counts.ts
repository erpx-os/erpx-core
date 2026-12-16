import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {nativeOwnerReadFirst} from './native-owner-read';
export async function frontUnreadHomeCount(db:SqlDatabase, actor:WorkContext, base:string, now:number) {
  // Match the unfiltered Home feed's audience; count all posts, including older pages.
  const row = await nativeOwnerReadFirst<{ count: number }>(db, actor.companyId, 'front_unread_home_count',
    [actor.companyId, actor.userId, now, now, actor.branchId, actor.branchId,
      actor.userId, now, actor.companyId, actor.userId, base]);
  return Number(row?.count ?? 0);
}
