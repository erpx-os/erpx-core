/** Compatibility entry; its legacy implementation is tracked in ownership.json. Generic GET reads are native-only (see adapters/native-count-read). */
export { countSchema, countActionSchema, canReadCounts, canPrepareCounts, canApproveCounts, canEditCount, canReviewCount, saveCount, transitionCount } from "@erpx/inventory-server/adapters/inventory-counts";
export type { CountRow } from "@erpx/inventory-server/domain/counts";
export { readScopedCount } from "../adapters/inventory-counts";
