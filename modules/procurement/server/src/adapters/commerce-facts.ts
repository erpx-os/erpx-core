import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from "@erpx/commerce-server/public/commerce-contracts";
import {nativeProcurementReadFirst} from "./native-procurement-read";
/** Owner-local read plans for the procurement-owned bill-match tables. Both
 * statements are planned by the Procurement command-plan and executed on the
 * caller's open unit; this adapter emits no SQL for these reads. */
export function CommerceProcurementFacts(db:SqlDatabase){return {
readProcurementBillMatchLines1:(facts:{invoice_id:string | number | null;id:string | number | null;})=>nativeProcurementReadFirst<Row>('procurement_rd_bill_match_lines_for_invoice',[facts.invoice_id,facts.id],db),
readProcurementBillMatches1:(facts:{invoice_id:string | number | null;companyId:string;})=>nativeProcurementReadFirst<Row>('procurement_rd_posted_bill_match_for_invoice',[facts.invoice_id,facts.companyId],db)
};}
