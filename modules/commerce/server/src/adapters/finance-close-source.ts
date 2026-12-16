import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeCommerceGuard,nativeCommerceReadPlan} from "./native-commerce-read";
/** Return guards and refund count projection preserve Finance's owned transaction.
 * The pending-refund count render is the native
 * `commerce_rd_dedupe_returns_pending_refund_count` kind
 * (retire.commerce.next-read-family-22), planned per call with the caller's
 * exact two binds; no statement text lives here. */
export function financeCloseCommerceSource(db:SqlDatabase){return {
 guard:(key:string,companyId:string,endDate:string|number|null)=>nativeCommerceGuard(db,key,"unfinished-returns",'commerce_rd_guard_return_pending_approved',[companyId,endDate]),
 reversalGuard:(key:string,label:string,invoiceId:string|number|null)=>nativeCommerceGuard(db,key,label,'commerce_rd_guard_return_invoice_unrejected',[invoiceId]),
 pendingRefundCount:(companyId:string,endDate:string|number|null)=>nativeCommerceReadPlan('commerce_rd_dedupe_returns_pending_refund_count',[companyId,endDate]).then(plan=>plan.sql),
};}
