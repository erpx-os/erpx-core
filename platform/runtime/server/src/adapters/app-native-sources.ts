import "server-only";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { planRuntimeControlPlane } from './native-runtime-control-plane';
export function runtimeAppSources(db: SqlDatabase) { return {
  jobsHeartbeat: async () => { const plan = await planRuntimeControlPlane('runtime_rd_jobs_heartbeat'); return db.prepare(plan.sql).bind(...plan.values).first<{ heartbeat_at: number; details_json: string }>(); },
  readyHeartbeat: async () => { const plan = await planRuntimeControlPlane('runtime_rd_jobs_ready_heartbeat'); return db.prepare(plan.sql).bind(...plan.values).first<{ heartbeat_at: number }>(); },
}; }
export async function customerHoldingBindingExists(db: PostgresDatabase, holdingId: string): Promise<boolean> {
  const plan = await planRuntimeControlPlane('runtime_rd_customer_holding_exists', [holdingId]);
  return Boolean((await db.pool.query(plan.sql, [...plan.values])).rowCount);
}
