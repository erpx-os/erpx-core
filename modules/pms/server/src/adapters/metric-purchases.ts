import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {pmsPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import { nativePmsReadFirst } from "./native-pms-read";
const capabilities = { "hotel-rooms": "pms.rooms", "hotel-occupancy": "pms.rooms", "hotel-adr": "pms.rooms", "hotel-revpar": "pms.rooms", "hotel-guest-account-balance": "pms.guest-accounts", "hotel-night-audit-blockers": "pms.night-audit" } as const;
export async function pmsMetricHistoryAccess(database: SqlDatabase, actor: WorkContext) {
  const mode = await pmsPackageEnforcementMode(), access = await readPurchasedAccesses(database, mode, actor.companyId, [...new Set(Object.values(capabilities))]);
  const current = mode === "disabled" ? { readable: true, reports: true } : await nativePmsReadFirst<{ readable: boolean; reports: boolean }>('pms_rd_metric_history_access', [actor.assignmentId, actor.userId, actor.role, actor.assignmentId, actor.userId, actor.role, actor.companyId, actor.branchId, actor.departmentId], database);
  return Object.fromEntries(Object.entries(capabilities).map(([id, capability]) => [id, access[capability].history && !!current?.readable && (id === "hotel-rooms" || !!current?.reports)])) as Record<keyof typeof capabilities, boolean>;
}
export async function requirePmsMetricPurchase(database: SqlDatabase, actor: WorkContext, id: string) {
  if (!(await pmsMetricHistoryAccess(database, actor))[id as keyof typeof capabilities]) throw new ApiError(403, "METRIC_SOURCE_UNAVAILABLE", "The Hotel metric requires its source package and current source authority.");
}
