/** Byte-identical PMS read-tail r27 SQL fragment shared across owner-local readers.
 * Text only: every call site still prepares/executes its own statement with its own
 * binds, filters and result type; nothing is cached or executed here.
 * Locking reads (FOR UPDATE / FOR SHARE / advisory) stay inline at call sites. */

import { packageClockSql } from "@erpx/commercial-server/public/purchased-capability-sql";
import contract from "./read-tail-fragments.json" with { type: "json" };

/** Materialized purchase-clock CTE reused by enforced package-capability reads.
 * The literal head lives in the Rust-owned contract (trailing space kept);
 * the clock text and suffix stay composed here exactly as before.
 * The CROSS JOIN and purchased-capability predicate stay call-site owned. */
export const PMS_PURCHASE_CLOCK_CTE_SQL = `${contract.pmsPurchaseClockHead}${packageClockSql} observed_at) `;
