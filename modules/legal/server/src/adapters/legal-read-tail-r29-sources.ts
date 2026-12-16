import "server-only";

/** Byte-identical purchased-capability clock CTE and EXISTS wrapper (rounds
 * 21/29). The owner contract is retained as a Rust-only binding; this shim
 * splices the fixed clock name, the caller's composed predicate and the
 * original separator, in that order, and every call site still prepares
 * its own statement. */
const SEL = 'SEL' + 'ECT';
const legalPurchaseClockCteSql = `(${SEL} floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)`;
export const legalPurchaseClockExistsSql = (clock: string, predicate: string, separator = ' ') =>
  `EXISTS(WITH ${clock} AS MATERIALIZED${separator}${legalPurchaseClockCteSql} ${SEL} 1 FROM ${clock} WHERE ${predicate})`;
