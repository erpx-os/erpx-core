import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { createCapacityPlanner, type CapacityInput } from "@erpx/planning-server/application/capacity";
import type { CapacityOperation } from "@erpx/planning-server/domain/capacity";
import {nativePlanningReadAll,nativePlanningReadFirst} from "./native-planning-read";

/** Bound to the caller's connection, including an existing native transaction.
 * The three fixed capacity statements are owner-planned native kinds; this
 * adapter only passes the retained positional values. */
export async function calculateProductionCapacity(db: SqlDatabase, actor: WorkContext, input: CapacityInput) {
  return createCapacityPlanner({
    repository: {
      operations: (specificationId, companyId) => nativePlanningReadAll<CapacityOperation>("capacity.operations", [specificationId, companyId], db),
      calendar: (resourceId, date) => nativePlanningReadFirst<{ available_minutes: number; version: number }>("capacity.calendar", [resourceId, date], db),
      allocatedMinutes: async (resourceId, date) => Number((await nativePlanningReadFirst<{ minutes: number }>("capacity.allocated-minutes", [resourceId, date], db))?.minutes ?? 0),
    }, error: (status, code, message) => new ApiError(status, code, message),
  })(actor.companyId, input);
}
