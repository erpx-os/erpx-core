import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {COMMERCE_LOCK_FINANCE_PAYMENT_A,COMMERCE_LOCK_FINANCE_PAYMENT_B,COMMERCE_LOCK_FINANCE_PAYMENT_C,COMMERCE_LOCK_FINANCE_READER,COMMERCE_LOCK_FINANCE_REFUND_A,COMMERCE_LOCK_FINANCE_REFUND_B,COMMERCE_LOCK_FINANCE_REFUND_C,nativeCommerceLockContract} from "./native-commerce-lock";

/** Physical Commerce ownership does not distinguish Sales from Supply. These
 * closed declarations follow actual same-Company order/fulfillment/return FKs.
 * A payment is included only when all its allocations belong to this owner;
 * one purchased invoice cannot reveal a mixed payment's other documents. */
function sources(kind:"sales"|"purchase"){
 const invoiceKind=kind==="sales"?"receivable":"payable",returnKind=kind==="sales"?"customer_return":"supplier_return";
 const invoice=`SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='${invoiceKind}' WHERE o.kind='${kind}'`;
 const returns=`SELECT r.* FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='${kind}' JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id JOIN (${invoice}) owned_invoice ON owned_invoice.id=r.invoice_id AND owned_invoice.company_id=r.company_id WHERE r.kind='${returnKind}' AND r.status IN ('approved','posted')`;
 const refund=`SELECT b.company_id,b.id FROM finance_refund_obligations b JOIN (${returns}) r ON r.id=b.return_id AND r.company_id=b.company_id AND r.invoice_id=b.invoice_id AND r.credit_journal_id=b.source_credit_journal_id WHERE r.status='posted' AND b.billing_correction_id IS NULL`;
/** Single-copy probes (family-21): each repeated EXISTS shape lives once;
 * every render stays byte-identical to its retired literal. */
 const ownedInvoiceProbe=(id:string,company:string)=>`SELECT 1 FROM (${invoice}) owned_invoice WHERE owned_invoice.id=${id} AND owned_invoice.company_id=${company}`;
 const allocationProbe=(tail="")=>`SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id${tail}`;
 const settledPayment=`SELECT p.company_id,p.id FROM finance_payments p WHERE p.status='settled' AND (
   (EXISTS(SELECT 1 FROM finance_allocations a JOIN (${invoice}) owned_invoice ON owned_invoice.id=a.invoice_id AND owned_invoice.company_id=a.company_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)
    AND NOT EXISTS(${allocationProbe(` AND (a.company_id<>p.company_id OR NOT EXISTS(${ownedInvoiceProbe("a.invoice_id","a.company_id")}))`)}))
   OR (NOT EXISTS(${allocationProbe()}) AND EXISTS(SELECT 1 FROM finance_refund_instructions instruction JOIN (${refund}) owned_refund ON owned_refund.id=instruction.obligation_id AND owned_refund.company_id=instruction.company_id WHERE instruction.payment_id=p.id AND instruction.company_id=p.company_id AND instruction.status='confirmed')))`;
 const payment=settledPayment;
 const journalPayment=kind==="purchase"?"purchasing_payments":"sales_payments";
 const unionSelect=(branch:string)=>`UNION SELECT ${branch}`;
 const journal=`WITH ${journalPayment} AS MATERIALIZED (${payment}) SELECT o.company_id,f.journal_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id WHERE o.kind='${kind}' AND f.journal_id IS NOT NULL
   ${unionSelect(`g.company_id,g.journal_id id FROM commerce_goods_valuations g JOIN commerce_fulfillments f ON f.id=g.fulfillment_id AND f.journal_id=g.journal_id JOIN commerce_orders o ON o.id=f.order_id AND o.company_id=g.company_id WHERE o.kind='${kind}'`)}
   ${unionSelect(`i.company_id,i.journal_id id FROM finance_invoices i JOIN (${invoice}) owned_invoice ON owned_invoice.id=i.id AND owned_invoice.company_id=i.company_id WHERE i.journal_id IS NOT NULL`)}
   ${unionSelect(`g.company_id,g.fx_journal_id id FROM commerce_invoice_goods_carrying g JOIN (${invoice}) owned_invoice ON owned_invoice.id=g.invoice_id AND owned_invoice.company_id=g.company_id WHERE g.fx_journal_id IS NOT NULL`)}
   ${unionSelect(`r.company_id,owned_journal.id FROM (${returns}) r CROSS JOIN LATERAL (VALUES(r.stock_journal_id),(r.credit_journal_id),(r.fx_journal_id),(r.goods_fx_journal_id)) owned_journal(id) WHERE owned_journal.id IS NOT NULL`)}
   ${unionSelect(`p.company_id,owned_journal.id FROM finance_payments p JOIN ${journalPayment} owned_payment ON owned_payment.id=p.id AND owned_payment.company_id=p.company_id CROSS JOIN LATERAL (VALUES(p.journal_id),(p.fx_journal_id)) owned_journal(id) WHERE owned_journal.id IS NOT NULL`)}
   `;
 const supplierBatchHead=(columns="",alias="",where="")=>`SELECT ${columns} FROM finance_supplier_batches${alias} WHERE ${where}`;
 const batchInstructionProbe=(extra="")=>`SELECT 1 FROM finance_supplier_instructions item WHERE item.batch_id=b.id${extra}`;
 const supplierBatch=kind==="purchase"?supplierBatchHead("b.company_id,b.id"," b",`EXISTS(${batchInstructionProbe()}) AND NOT EXISTS(${batchInstructionProbe(` AND NOT EXISTS(${ownedInvoiceProbe("item.invoice_id","b.company_id")})`)})`):supplierBatchHead("company_id,id","","FALSE");
 return {invoice,journal,payment,refund,"supplier-batch":supplierBatch};
}
export const commerceFinanceRecordSources={sales:sources("sales"),purchase:sources("purchase")} as const;
/** Ordinary Commerce sources: settled payments and actual owner FKs only.
 * Correction and reversal history is proven by the native Finance document
 * kinds and retained journal source fragments, not composed here. Finance
 * selects the ordinary relation from an actual native read and repeats it
 * through final effects. */
export const commerceSalesFinanceOrdinaryRecordSources=sources("sales");
export const commercePurchaseFinanceOrdinaryRecordSources=sources("purchase");

/** Keep actual source relationships, including absent mixed allocations,
 * stable through the included Finance command/Files transaction. */
export function commerceFinanceSourceReadLocks(database:SqlDatabase,paymentWriter=false,refundCashWriter=false){
 if(refundCashWriter)return [...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_REFUND_A,database),...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_REFUND_B,database),...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_REFUND_C,database)];
 return paymentWriter?[...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_PAYMENT_A,database),...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_PAYMENT_B,database),...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_PAYMENT_C,database)]:nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_READER,database);
}
