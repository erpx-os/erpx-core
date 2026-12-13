import "server-only";
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import { assertionPlan } from "@erpx/workflow-server/public/command-assertions";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import contract from "./ecommerce-read-tail-r16-sources.json" with { type: "json" };

/**
 * Native-owned Ecommerce read-tail r16 plan adapter. The fixed
 * listing-evidence reads and listing version guard live in the owner JSON
 * contract (bound into `erpx-ecommerce-server` with `include_str!`); this
 * bridge selects a closed kind and prepares the returned statement on the
 * caller's already-open unit. It emits no SQL of its own and accepts no
 * caller-supplied statement or relation name.
 */
type PlanSource = typeof contract;
type EcommerceR16Source = keyof PlanSource;

export const RD_LISTING_WITNESS = "ecommerce_rd_listing_witness" as const;
export const RD_LISTING_IMAGE = "ecommerce_rd_listing_image" as const;
export const RD_LISTING_CHANNEL_ROW = "ecommerce_rd_listing_channel_row" as const;
export const GD_LISTING_VERSION = "ecommerce_guard_listing_version" as const;

type EcommerceR16PlanId =
  | typeof RD_LISTING_WITNESS
  | typeof RD_LISTING_IMAGE
  | typeof RD_LISTING_CHANNEL_ROW
  | typeof GD_LISTING_VERSION;

const sources: Record<EcommerceR16PlanId, { source: EcommerceR16Source; guard: boolean; binds: number }> = {
  [RD_LISTING_WITNESS]: { source: "ecommerceListingWitnessRead", guard: false, binds: 2 },
  [RD_LISTING_IMAGE]: { source: "ecommerceListingImageRead", guard: false, binds: 2 },
  [RD_LISTING_CHANNEL_ROW]: { source: "ecommerceListingChannelRowRead", guard: false, binds: 2 },
  [GD_LISTING_VERSION]: { source: "ecommerceListingVersionGuard", guard: true, binds: 3 },
};

function planned(kind: EcommerceR16PlanId, values: readonly unknown[]): Readonly<{ sql: string; values: readonly unknown[] }> {
  const entry = sources[kind];
  if (!entry || values.length !== entry.binds) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  const sql = contract[entry.source];
  if ((sql.match(/\?/g) ?? []).length !== entry.binds) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  return { sql, values };
}

/** Prepare one fixed caller-unit listing read on the caller's open unit. */
export function ecommerceNativeListingRead(database: SqlDatabase, kind: EcommerceR16PlanId, values: readonly unknown[]): SqlStatement {
  if (!sources[kind] || sources[kind].guard) throw new Error("ECOMMERCE_NATIVE_READ_KIND_REQUIRED");
  return nativeStatement(database, planned(kind, values));
}

/**
 * Package one fixed listing guard as a caller-unit command assertion. The
 * witness kind compares the frozen witness statement against the observed
 * witness (three binds: the two statement binds plus the witness); the
 * version kind asserts the frozen EXISTS guard directly (three binds).
 */
export function ecommerceNativeListingGuard(database: SqlDatabase, key: string, step: string, kind: EcommerceR16PlanId, values: readonly unknown[]) {
  if (!sources[kind] || !sources[kind].guard && kind !== RD_LISTING_WITNESS) throw new Error("ECOMMERCE_NATIVE_GUARD_KIND_REQUIRED");
  if (kind === RD_LISTING_WITNESS) {
    if (values.length !== 3) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
    const inner = planned(kind, values.slice(0, 2));
    return assertionPlan(database, key, step, { sql: `(${inner.sql})::jsonb=?::jsonb`, values });
  }
  return assertionPlan(database, key, step, planned(kind, values));
}
