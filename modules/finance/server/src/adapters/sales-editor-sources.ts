import 'server-only';
import {nativeFinanceReadAll} from './native-finance-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {commerceFinanceJoinedFacts} from '@erpx/finance-server/adapters/commerce-joined-facts';
import {nativeFinanceLockEffect} from './native-finance-lock';
export function salesEditorFinanceSourceReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_sales_editor_sources_share',[],database)];}

/** The Sales editor needs customer labels and its original posting currency.
 * Supplier, balance, bank and other Finance reference images stay on the server. */
export async function salesEditorFinanceReferences(database:SqlDatabase,companyId:string){
 const configuration=await commerceFinanceJoinedFacts(database).readCommerceSettings1({companyId});
 if(!configuration)return null;
 const currency=String(configuration.currency),customers=(await nativeFinanceReadAll<{id:string;name:string;kind:string;status:string;currency:string}>('finance_rd_sales_editor_customers', [companyId,currency], database)).results;
 return {currency,customers};
}
