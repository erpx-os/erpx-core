import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { executeNativeFirst } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead } from "./native-control-read-plan";
export function calendarAccessIdentityAccessFacts(db: SqlDatabase) { return { permission: async (actor: WorkContext, permission: string) => executeNativeFirst(db, await planIdentityControlRead("pc_role_allows_query", [actor.role, actor.companyId, permission])) }; }
