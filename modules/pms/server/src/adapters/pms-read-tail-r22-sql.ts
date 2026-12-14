/** Byte-identical PMS read-tail r22 SQL fragments shared across owner-local readers.
 * Text only: every call site still prepares/executes its own statement with its own
 * binds, filters and result type; nothing is cached or executed here.
 * Locking reads (FOR UPDATE / FOR SHARE / advisory) stay inline at call sites. */

import { pmsSourcesSql } from "@erpx/pms-server/adapters/pms/source-query";
import contract from "./read-tail-fragments.json" with { type: "json" };

/** Parameterized recipient FROM fragment used by source-scoped point and set
 * reads. The literal head lives in the Rust-owned contract; the sources text
 * and suffix stay composed here exactly as before. */
export const PMS_RECIPIENT_FROM_SQL = `${contract.pmsRecipientFromHead}${pmsSourcesSql}) pr`;


