import "server-only";
import { pmsJournalIdentityUnionSql } from "./pms-read-tail-r39-sql";
import { pmsPaymentUnionSql } from "./pms-read-tail-r44-sql";
import { pmsDocumentIdentityFromSql } from "./pms-read-tail-r58-sql";
import {nativePmsLockStatement} from "./native-pms-read";
import contract from "./read-tail-fragments.json" with { type: "json" };
/** Closed Finance-payment identity union shared by the Hotel document reader and
 * package settlement sources. Text only: callers keep their own scope/authority
 * guards, binds and transaction. The sole variant is the optional `id` output
 * alias on the document finance_id column; no table, predicate or SQL is caller-supplied. */
export function pmsPaymentIdentityUnionSql(aliasDocumentId: boolean): string {
  return pmsPaymentUnionSql('identity', aliasDocumentId);
}
/** Only actual Hotel document/posting identities reach the Finance reader. */
export const pmsFinanceRecordSources = {
  invoice: `${contract.pmsInvoiceIdentityHead}${pmsDocumentIdentityFromSql('invoice')}`,
  journal: pmsJournalIdentityUnionSql('identity'),
  payment: pmsPaymentIdentityUnionSql(true),
} as const;

/** Query-free source leases for retained Finance document identities. */
export function pmsFinanceRecordSourceReadLocks(database:import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase){return nativePmsLockStatement('pms_lock_finance_record_sources',[],database);}

