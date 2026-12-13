import "server-only";
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import { assertionPlan } from "@erpx/workflow-server/public/command-assertions";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import contract from "./ecommerce-read-tail-r33-sources.json" with { type: "json" };

/**
 * Native-owned Ecommerce read-tail r33 plan adapter. The exact fixed
 * purchase-boundary scope reads and guards live in the owner JSON contract
 * (bound into `erpx-ecommerce-server` with `include_str!`); this bridge
 * selects a closed kind, substitutes the named runtime-owned fragment
 * fills (PMS scheduled-feature predicate, identity-access assignment read,
 * commerce/finance settlement projections) and prepares the returned
 * statement on the caller's already-open unit. It emits no SQL of its own
 * and accepts no caller-supplied statement or relation name.
 */
type PlanSource = typeof contract;
type EcommerceR33Source = keyof PlanSource;

export const RD_FILE_ALLOWED = "ecommerce_rd_file_allowed" as const;
export const RD_FILE_REVIEWER = "ecommerce_rd_file_reviewer" as const;
export const RD_PURCHASE_RELEASE = "ecommerce_rd_purchase_release" as const;
export const RD_PURCHASE_MODULE_ASSIGNMENT = "ecommerce_rd_purchase_module_assignment" as const;
export const RD_PURCHASE_RECEIPT = "ecommerce_rd_purchase_receipt" as const;
export const RD_PACKAGE_OBLIGATIONS = "ecommerce_rd_package_obligations" as const;
export const GD_FILE_AUTHORITY = "ecommerce_guard_file_authority" as const;
export const GD_FILE_REVIEW = "ecommerce_guard_file_review" as const;
export const GD_FILE_MODULE = "ecommerce_guard_file_module" as const;

type EcommerceR33PlanId =
  | typeof RD_FILE_ALLOWED
  | typeof RD_FILE_REVIEWER
  | typeof RD_PURCHASE_RELEASE
  | typeof RD_PURCHASE_MODULE_ASSIGNMENT
  | typeof RD_PURCHASE_RECEIPT
  | typeof RD_PACKAGE_OBLIGATIONS
  | typeof GD_FILE_AUTHORITY
  | typeof GD_FILE_REVIEW
  | typeof GD_FILE_MODULE;

const sources: Record<EcommerceR33PlanId, { source: EcommerceR33Source; guard: boolean; tokens: readonly string[]; binds: number }> = {
  [RD_FILE_ALLOWED]: { source: "ecommerceFileAllowedRead", guard: false, tokens: ["{featurePredicate}"], binds: 3 },
  [RD_FILE_REVIEWER]: { source: "ecommerceFileReviewerRead", guard: false, tokens: ["{assignmentRecordsReview}", "{assignmentCommerceApprove}"], binds: 9 },
  [RD_PURCHASE_RELEASE]: { source: "ecommercePurchaseReleaseRead", guard: false, tokens: ["{featurePredicate}"], binds: 1 },
  [RD_PURCHASE_MODULE_ASSIGNMENT]: { source: "ecommercePurchaseModuleAssignmentRead", guard: false, tokens: [], binds: 2 },
  [RD_PURCHASE_RECEIPT]: { source: "ecommercePurchaseReceiptRead", guard: false, tokens: [], binds: 5 },
  [RD_PACKAGE_OBLIGATIONS]: { source: "ecommercePackageObligationsRead", guard: false, tokens: ["{commerceProducts}", "{financeParties}", "{commerceWarehouses}", "{commerceOrders}", "{commerceDeliveries}", "{commerceReturns}"], binds: 1 },
  [GD_FILE_AUTHORITY]: { source: "ecommerceFileAuthorityGuard", guard: true, tokens: ["{assignmentCommerceSales}"], binds: 6 },
  [GD_FILE_REVIEW]: { source: "ecommerceFileReviewGuard", guard: true, tokens: ["{assignmentRecordsReview}", "{assignmentCommerceApprove}"], binds: 9 },
  [GD_FILE_MODULE]: { source: "ecommerceFileModuleGuard", guard: true, tokens: ["{featurePredicate}"], binds: 3 },
};

function planned(
  kind: EcommerceR33PlanId,
  fills: Readonly<Record<string, string>>,
  values: readonly unknown[],
): Readonly<{ sql: string; values: readonly unknown[] }> {
  const entry = sources[kind];
  if (!entry || values.length !== entry.binds) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  let sql = contract[entry.source];
  for (const token of entry.tokens) {
    if (!sql.includes(token)) throw new Error("ECOMMERCE_NATIVE_PLAN_FILL_INVALID");
    const value = fills[token.slice(1, -1)];
    if (typeof value !== "string" || !value) throw new Error("ECOMMERCE_NATIVE_PLAN_FILL_INVALID");
    sql = sql.split(token).join(value);
  }
  if (/\{[a-zA-Z]+\}/.test(sql) || (sql.match(/\?/g) ?? []).length !== values.length) {
    throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  }
  return { sql, values };
}

/** Prepare one fixed caller-unit scope read on the caller's open unit. */
export function ecommerceNativeGuardRead(
  database: SqlDatabase,
  kind: EcommerceR33PlanId,
  fills: Readonly<Record<string, string>>,
  values: readonly unknown[],
): SqlStatement {
  if (!sources[kind] || sources[kind].guard) throw new Error("ECOMMERCE_NATIVE_READ_KIND_REQUIRED");
  return nativeStatement(database, planned(kind, fills, values));
}

/** Package one fixed purchase-boundary guard as a caller-unit command assertion. */
export function ecommerceNativePurchaseGuard(
  database: SqlDatabase,
  key: string,
  step: string,
  kind: EcommerceR33PlanId,
  fills: Readonly<Record<string, string>>,
  values: readonly unknown[],
) {
  if (!sources[kind] || !sources[kind].guard) throw new Error("ECOMMERCE_NATIVE_GUARD_KIND_REQUIRED");
  return assertionPlan(database, key, step, planned(kind, fills, values));
}
