import {supplierPaymentSourceOptions} from "@erpx/finance-server/adapters/supplier-payment-purchases";
import {nativeFinanceReadAll,nativeFinanceReadFirst} from "./native-finance-read";
import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {SupplierPaymentRow as Row} from "@erpx/procurement-server/public/supplier-payment-contract";
/** Bounded read port consumed by the procurement supplier-payment application.
 *  Every statement is planned by the native Finance owner and executed on the
 *  caller's already-open unit. No TypeScript SQL remains: the purchase source
 *  fence, the invoiceId picker and the canPay bank gate are composition inputs. */
export interface SupplierPaymentReadPort{
  batch(id:string):Promise<Row|null>;
  item(id:string):Promise<Row|null>;
  list(forWork:boolean):Promise<Row[]>;
  workspace(id:string|undefined,batch:Row|null):Promise<{items:Row[];invoices:Row[];accounts:Row[];periods:Row[];bank:Row[]}>;
}
export function supplierPaymentRepository(write:SqlDatabase,actor:WorkContext,options:{invoiceId?:string}={}):SupplierPaymentReadPort{return {
  batch:(id:string)=>nativeFinanceReadFirst<Row>('finance_rd_supplier_batch_row',[id,actor.companyId],write),
  item:(id:string)=>nativeFinanceReadFirst<Row>('finance_rd_supplier_instruction_row',[id,actor.companyId],write),
  async list(forWork:boolean){
   const source=await supplierPaymentSourceOptions(write,actor);
   return (await nativeFinanceReadAll<Row>(forWork?'finance_rd_supplier_batch_work_list':'finance_rd_supplier_batch_list',[actor.companyId,source.sourceOnly],write)).results;
  },async workspace(id:string|undefined,batch:Row|null){
   const source=await supplierPaymentSourceOptions(write,actor);
   const [items,invoices,accounts,periods,bank]=await Promise.all([
    id?nativeFinanceReadAll<Row>('finance_rd_supplier_batch_items',[id],write):Promise.resolve({results:[] as Row[]}),
    !id?nativeFinanceReadAll<Row>(options.invoiceId?'finance_rd_supplier_batch_invoice':'finance_rd_supplier_batch_invoices',options.invoiceId?[actor.companyId,source.sourceOnly,options.invoiceId]:[actor.companyId,source.sourceOnly],write):Promise.resolve({results:[] as Row[]}),
    nativeFinanceReadAll<Row>('finance_rd_supplier_batch_accounts',[actor.companyId],write),
    nativeFinanceReadAll<Row>('finance_rd_supplier_batch_periods',[actor.companyId],write),
    batch&&hasPermission(actor,'finance.pay')?nativeFinanceReadAll<Row>('finance_rd_supplier_batch_bank',[actor.companyId,batch.bank_account_id,source.sourceOnly,batch.currency,batch.planned_date,batch.id],write):Promise.resolve({results:[] as Row[]}),
   ]);
   return {items:items.results,invoices:invoices.results,accounts:accounts.results,periods:periods.results,bank:bank.results};
  }
  };}
