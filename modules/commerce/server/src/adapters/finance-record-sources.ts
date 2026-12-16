import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {COMMERCE_LOCK_FINANCE_PAYMENT_A,COMMERCE_LOCK_FINANCE_PAYMENT_B,COMMERCE_LOCK_FINANCE_PAYMENT_C,COMMERCE_LOCK_FINANCE_READER,COMMERCE_LOCK_FINANCE_REFUND_A,COMMERCE_LOCK_FINANCE_REFUND_B,COMMERCE_LOCK_FINANCE_REFUND_C,nativeCommerceLockContract} from "./native-commerce-lock";
import {nativeCommerceReadPlan} from "./native-commerce-read";

/** Finance record sources are Commerce-owned zero-bind fragments
 * (`commerce_rd_finance_record_*` in `native_commerce_read_sql.rs`,
 * retire.commerce.next-read-family-21): the exact texts the retired
 * TypeScript builder rendered, probes included. Each kind is planned once
 * through the owner command-plan route and cached; a rejected plan evicts
 * so the next call retries. No statement text lives here. */
const KINDS={
 sales:{invoice:"commerce_rd_finance_record_sales_invoice",journal:"commerce_rd_finance_record_sales_journal",payment:"commerce_rd_finance_record_sales_payment",refund:"commerce_rd_finance_record_sales_refund","supplier-batch":"commerce_rd_finance_record_sales_supplier_batch"},
 purchase:{invoice:"commerce_rd_finance_record_purchase_invoice",journal:"commerce_rd_finance_record_purchase_journal",payment:"commerce_rd_finance_record_purchase_payment",refund:"commerce_rd_finance_record_purchase_refund","supplier-batch":"commerce_rd_finance_record_purchase_supplier_batch"},
} as const;
export type CommerceFinanceRecordSide=keyof typeof KINDS;
export type CommerceFinanceRecordPart=keyof (typeof KINDS)["sales"];
const cache=new Map<string,Promise<string>>();
export function commerceFinanceRecordSource(side:CommerceFinanceRecordSide,part:CommerceFinanceRecordPart):Promise<string>{
 const kind=KINDS[side][part];
 let sql=cache.get(kind);
 if(!sql){sql=nativeCommerceReadPlan(kind,[]).then(plan=>plan.sql);sql.catch(()=>cache.delete(kind));cache.set(kind,sql);}
 return sql;
}

/** Keep actual source relationships, including absent mixed allocations,
 * stable through the included Finance command/Files transaction. */
export function commerceFinanceSourceReadLocks(database:SqlDatabase,paymentWriter=false,refundCashWriter=false){
 if(refundCashWriter)return [...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_REFUND_A,database),...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_REFUND_B,database),...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_REFUND_C,database)];
 return paymentWriter?[...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_PAYMENT_A,database),...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_PAYMENT_B,database),...nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_PAYMENT_C,database)]:nativeCommerceLockContract(COMMERCE_LOCK_FINANCE_READER,database);
}
