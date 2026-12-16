import "server-only";
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import plans from "./commercial-native-plans.json" with { type: "json" };

/** Lock kinds shared with the Rust Commercial lock registry
 * (`domain/owner_read.rs` statement kinds over the same JSON contract). */
const COMMERCIAL_LOCK_WRITER_FENCE = 'package-grants.writer-fence';
const COMMERCIAL_LOCK_SETTLEMENT_SOURCES = 'package-grants.settlement-sources';
export const COMMERCIAL_LOCK_COMPANY_FENCE = 'purchase-boundary.company-fence';
export const COMMERCIAL_LOCK_HOLDING_SWEEP = 'purchase-boundary.holding-sweep';
export const COMMERCIAL_LOCK_COMPANY_GRANT_IDS = 'purchase-boundary.company-grant-ids';
export const COMMERCIAL_LOCK_HOLDING_GRANT_PAIRS = 'purchase-boundary.holding-grant-pairs';

const LOCK_CONTRACT = {
  [COMMERCIAL_LOCK_WRITER_FENCE]: plans.locks.writerFence,
  [COMMERCIAL_LOCK_SETTLEMENT_SOURCES]: plans.locks.settlementSources,
  [COMMERCIAL_LOCK_COMPANY_FENCE]: plans.locks.companyFence,
  [COMMERCIAL_LOCK_HOLDING_SWEEP]: plans.locks.holdingSweep,
  [COMMERCIAL_LOCK_COMPANY_GRANT_IDS]: plans.locks.companyGrantIds,
  [COMMERCIAL_LOCK_HOLDING_GRANT_PAIRS]: plans.locks.holdingGrantPairs,
} as const;
type CommercialLockKind = keyof typeof LOCK_CONTRACT;

function unavailable(): never {
  throw new ApiError(503, 'COMMERCIAL_LOCK_UNAVAILABLE', 'The native Commercial lock plan is unavailable.');
}

/** Prepare one allow-listed lock synchronously from the owner JSON contract.
 * Cross-owner callers batch these with their own statements and keep their
 * synchronous exports, lock order and transaction scope; Rust binds the
 * same bytes through the Commercial registry `statement()` kinds over this
 * contract (Projects `nativeProjectLockStatement` precedent). Unknown kinds
 * and bind-count mismatches fail closed. */
export function nativeCommercialLockStatement(
  database: SqlDatabase,
  kind: CommercialLockKind,
  values: readonly unknown[],
) {
  const sql = (LOCK_CONTRACT as Readonly<Record<string, string>>)[kind];
  if (!sql || (sql.match(/\?/g) ?? []).length !== values.length) return unavailable();
  return nativeStatement(database, { sql, values });
}

/** Acquire before Company advisory locks or owner row/table locks. Ordinary
 * writers coexist; a settlement snapshot excludes them before reading sources.
 * LOCK establishes no SERIALIZABLE data snapshot, including when it must wait.
 * The exact bytes live in the owner JSON contract included by the native
 * Commercial registry; this adapter emits no SQL literal. */
export function packageWriterFence(database: SqlDatabase) {
  return nativeCommercialLockStatement(database, COMMERCIAL_LOCK_WRITER_FENCE, []);
}
export async function lockPackageSettlementSources(database: SqlDatabase) {
  await nativeCommercialLockStatement(database, COMMERCIAL_LOCK_SETTLEMENT_SOURCES, []).run();
}
