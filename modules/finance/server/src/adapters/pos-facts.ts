import "server-only";
import { nativeFinanceReadAll } from './native-finance-read';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
type PosRow = Record<string,string|number|boolean|null>;
export function PosReadFinanceFacts(db:SqlDatabase){return {
readFinanceAccounts1:async(facts:{company:string;})=>(await nativeFinanceReadAll<PosRow>('finance_rd_pos_bank_accounts',[facts.company],db)).results,
readFinanceBankTransactions1:async(facts:{company:string;fact1:unknown;currency:string | number | boolean | null;amount_minor:string | number | boolean | null;reference:string | number | boolean | null;business_date:string | number | boolean | null;})=>(await nativeFinanceReadAll<PosRow>('finance_rd_pos_bank_transaction_candidates',[facts.company,facts.fact1,facts.currency,facts.amount_minor,facts.reference,facts.business_date],db)).results,
readFinanceBankTransactions2:async(facts:{company:string;})=>(await nativeFinanceReadAll<PosRow>('finance_rd_pos_unmatched_bank_transactions',[facts.company],db)).results,
readFinanceAccounts2:async(facts:{company:string;})=>(await nativeFinanceReadAll<PosRow>('finance_rd_pos_active_accounts',[facts.company],db)).results,
readFinanceCharts1:async(facts:{company:string;})=>(await nativeFinanceReadAll<PosRow>('finance_rd_pos_charts',[facts.company],db)).results
};}
