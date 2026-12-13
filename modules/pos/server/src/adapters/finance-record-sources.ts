import "server-only";
import {posFinanceRecordPaymentHeadSql} from "./read-tail-r45-finance-record-payment-head-sql";
import {nativePosLock} from "./native-pos-lock";
import contract from "./owner-projection-fragments.json" with { type: "json" };
/** Closed retained identities, declared by POS. Source labels in Finance input
 * are not evidence that a journal/invoice belongs to a POS transaction. Exact
 * bytes live in the Rust-owned `owner-projection-fragments.json` contract
 * (`owner_projection_fragments`); no statement token remains in TypeScript. */
export const posFinanceRecordSources = {
  invoice: contract.financeRecordInvoice,
  journal: contract.financeRecordJournal,
  payment: `${posFinanceRecordPaymentHeadSql()} FROM pos_payments WHERE finance_payment_id IS NOT NULL`,
} as const;

/** Query-free source leases for retained Finance document identities. */
export function posFinanceRecordSourceReadLocks(database:import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase){return nativePosLock("pos_lock_finance_record_sources",database);}
