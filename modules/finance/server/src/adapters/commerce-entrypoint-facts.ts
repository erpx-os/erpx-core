import {nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
export function commerceEntrypointFinanceFacts(db:SqlDatabase){return {
 partyKind:(id:string,companyId:string)=>nativeFinanceReadFirst<{kind:string}>('finance_rd_commerce_party_kind',[id,companyId],db),
 editedPartyKind:(id:string,companyId:string)=>nativeFinanceReadFirst<{kind:string}>('finance_rd_commerce_edited_party_kind',[id,companyId],db),
 fxAccounts:(companyId:string)=>nativeFinanceReadAll<Record<string,string|number|null>>('finance_rd_commerce_fx_accounts',[companyId],db)
};}
