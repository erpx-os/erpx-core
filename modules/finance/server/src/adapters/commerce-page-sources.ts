import "server-only";
import {nativeFinanceReadStatement} from './native-finance-read';
/** Native-planned Commerce parties page fragment. The Rust registry owns
 * the byte-identical parties statement; the caller splices the planned
 * fragment into its list-page wrapper with the same three scoped binds.
 * No statement text remains in TypeScript. */
export const commerceFinancePageSources={parties:async(companyId:string,partyKind:string)=>{const plan=await nativeFinanceReadStatement('finance_rd_commerce_parties_paged',[companyId,partyKind,partyKind]);return {sql:plan.sql,args:[...plan.values]};}};
