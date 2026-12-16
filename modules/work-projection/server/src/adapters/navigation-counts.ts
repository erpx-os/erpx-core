import "server-only";
import {publicScope,type WorkContext} from "@erpx/identity-access-server/public/authorization";
import {workspaceBase} from "@erpx/work-projection-ui/lib/workspace";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {frontUnreadHomeCount} from "@erpx/collaboration-server/public/work-ui-home-counts";
import {createNavigationCountService} from "@erpx/work-projection-server/application/navigation-counts";

// Prod mark-read writes go through the mounted native navigation route
// ({action:"read-home"}); the former TS cursor client had no prod consumer.
function bind(db:SqlDatabase){return createNavigationCountService({
  now:Date.now,
  base:actor=>workspaceBase(publicScope(actor)),
  unread:(actor,base,now)=>frontUnreadHomeCount(db,actor,base,now),
});}
export function unreadHomeCount(db:SqlDatabase,actor:WorkContext,now=Date.now()){return bind(db).unreadHomeCount(actor,now);}
