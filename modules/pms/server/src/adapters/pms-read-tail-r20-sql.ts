/** Byte-identical PMS read-tail r20 SQL shared across owner-local projection sources.
 * Text only: every consumer keeps its own guards, filters, binds and transaction;
 * nothing is cached or executed here.
 * Locking reads (for update / advisory) are intentionally not part of this set. */

import contract from "./read-tail-fragments.json" with { type: "json" };

/** Closed pms_properties projection with explicit owned columns. Exact bytes
 * live in the Rust-owned `read-tail-fragments.json` contract. */
export const PMS_PROPERTIES_PROJECTION_SQL = contract.pmsPropertiesProjection;

/** Closed pms_records projection with explicit owned columns. Exact bytes
 * live in the Rust-owned `read-tail-fragments.json` contract. */
export const PMS_RECORDS_PROJECTION_SQL = contract.pmsRecordsProjection;
