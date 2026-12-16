import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import {nativeCommerceGuard,nativeCommerceReadAll,nativeCommerceReadFirst} from './native-commerce-read';
import {COMMERCE_LOCK_SERVICE_REFUND_SOURCES,nativeCommerceLockContract} from './native-commerce-lock';
type Row = Record<string, string | number | null>;
export async function refundCashAccounts(db:SqlDatabase,actor:WorkContext,owner:Row){
 if(await serviceRefundCashOwnerShape(db,actor,String(owner.id)))return nativeCommerceReadAll<Row>('commerce_rd_service_refund_cash_accounts',[actor.companyId,owner.id],db);
 return nativeCommerceReadAll<Row>('commerce_rd_refund_cash_accounts',[actor.companyId,owner.chart_id,owner.balance_account_id,owner.billing_correction_id??null],db);
}
/** Shape only: this chooses an owned constructor, never an account or authority. */
export async function serviceRefundCashOwnerShape(db:SqlDatabase,actor:WorkContext,id:string){
 return !!await nativeCommerceReadFirst('commerce_rd_service_refund_cash_owner_shape',[id,actor.companyId],db);
}
export function refundCashAccountGuard(db: SqlDatabase, actor: WorkContext, key: string, facts: {
    cashAccountId: string;
    chartId: Row[string];
    balanceAccountId: Row[string];
    billingCorrectionId: Row[string];
    serviceCash?:ServiceRefundCashSource;
}) {
 if(facts.serviceCash){
  if(facts.serviceCash.cashAccountId!==facts.cashAccountId)throw new Error('SERVICE_REFUND_CASH_SELECTION_MISMATCH');
  return serviceRefundCashSourceGuard(db,actor,key,facts.serviceCash);
 }
 return nativeCommerceGuard(db, key, 'cash-account', 'commerce_rd_guard_refund_cash_account', [facts.cashAccountId, actor.companyId, facts.chartId, facts.balanceAccountId, facts.billingCorrectionId]); }
export function refundForeignCreditGuard(db: SqlDatabase, key: string, id: Row[string], sourceBase: number) { return nativeCommerceGuard(db, key, 'source-credit', 'commerce_rd_guard_refund_foreign_credit', [id, sourceBase]); }
export async function billingCorrectionExternalCredit(db: SqlDatabase, invoiceId: string) { return nativeCommerceReadFirst<Record<string, unknown>>('commerce_rd_billing_correction_external_credit', [invoiceId], db); }

/** Closed original Service receipt provenance. No account/source SQL is accepted. */
export type ServiceRefundCashSource={obligationId:string;cashAccountId:string;image:string};
export async function readServiceRefundCashSource(db:SqlDatabase,actor:WorkContext,obligationId:string,cashAccountId:string):Promise<ServiceRefundCashSource|null>{
 const image=await nativeCommerceReadFirst<string>('commerce_rd_service_refund_cash_source',[actor.companyId,obligationId,cashAccountId],db);
 return image?{obligationId,cashAccountId,image}:null;
}
export function serviceRefundCashSourceGuard(db:SqlDatabase,actor:WorkContext,key:string,source:ServiceRefundCashSource){
 return nativeCommerceGuard(db,key,'service-refund-cash-source','commerce_rd_guard_service_refund_cash_source',[actor.companyId,source.obligationId,source.cashAccountId,source.image]);
}

/** Query-free Commerce-only additions; Finance declares its own references. */
export function serviceRefundCashSourceReadLocks(db:SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_SERVICE_REFUND_SOURCES,db);}
