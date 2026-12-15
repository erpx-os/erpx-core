/**
 * Commercial-owned client surface for the native purchase boundary.
 * Importer owners adopt this one entry point instead of reaching into
 * adapter internals: locks, capability checks, reads, the legacy sync
 * boundary, the pre-planned deferred boundary, and failure mapping.
 * No statement text lives here; every plan is native-owned and every
 * statement executes on the caller's own database/unit.
 */
export { primePurchaseBoundary, purchaseCommandBoundary, runPurchaseBoundary, purchaseCommandFailure, observePurchaseResults, companyPurchaseReadLocks, holdingPurchaseReadLocks, checkPurchasedCapability, readPurchasedAccess, readPurchasedAccesses } from "@erpx/commercial-server/adapters/purchase-command-boundary";
export type { PurchasedAccess, PrimedPurchaseBoundary } from "@erpx/commercial-server/adapters/purchase-command-boundary";
