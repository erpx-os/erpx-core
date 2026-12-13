import "server-only";
import { nativePpLock } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import contract from "./finance-record-sources.json" with { type: "json" };

/** Closed owner identities for retained Payroll ledger history. Adjustments
 * and final pay post through the same run posting. Payment batches also serve
 * other owners, so only an actual Payroll batch, run and item are included.
 * Payroll does not own generic Finance invoices or payments by source label.
 *
 * The exact rendered journal bytes now live in the Rust-owned
 * `finance-record-sources.json` contract (`finance_record_sources`), pinned
 * byte-identically in
 * `tests/unit/people_payroll/finance-record-journal-native.test.ts`; this
 * adapter carries no statement token and keeps the export shape unchanged.
 * CROSS-OWNER CONSUMER (retained TypeScript, removal documented): Finance
 * `document-purchases.ts` splices `payrollFinanceRecordSources.journal` as
 * SQL text through its owner-existence join under the `people.payroll`
 * capability, so it cannot use a row-returning native read yet. It needs a
 * native Payroll owner port mounted by composition plus its own consumer
 * cutover before this projection text is retired. */
export const payrollFinanceRecordSources = {
  journal: contract.payrollFinanceJournal,
} as const;

/** Query-free native Payroll relationships; this never purchases Payroll. */
export function payrollFinanceRecordSourceReadLocks(database:import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase){return nativePpLock('pp_lock_payroll_finance_record_sources',[]).withContext({db:database});}
