import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {posPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import { nativePosMetricHistoryScopeStatement } from "./native-pos-core-statement";
const capabilities = { "pos-sales": "pos.sales", "net-pos-sales": "pos.sales", "pos-payment-mix": "pos.payments" } as const;
export async function posMetricHistoryAccess(database: SqlDatabase, actor: WorkContext) {
  const mode = await posPackageEnforcementMode(), access = await readPurchasedAccesses(database, mode, actor.companyId, [...new Set(Object.values(capabilities))]);
  const current = mode === "disabled" || !!(await nativePosMetricHistoryScopeStatement<{ allowed: boolean }>(database, actor))?.allowed;
  return Object.fromEntries(Object.entries(capabilities).map(([id, capability]) => [id, access[capability].history && current])) as Record<keyof typeof capabilities, boolean>;
}
export async function requirePosMetricPurchase(database: SqlDatabase, actor: WorkContext, id: string) {
  if (!(await posMetricHistoryAccess(database, actor))[id as keyof typeof capabilities]) throw new ApiError(403, "METRIC_SOURCE_UNAVAILABLE", "The POS metric requires its source package and current source authority.");
}
