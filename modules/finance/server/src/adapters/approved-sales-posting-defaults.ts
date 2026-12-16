import 'server-only';
import {nativeFinanceReadAll} from './native-finance-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {CommercePostingSetupConfiguration} from '@erpx/commerce-server/public/posting-setup';
import {commerceFinanceJoinedFacts} from '@erpx/finance-server/adapters/commerce-joined-facts';

type Edition={id:string;version:number;status:string;chart_id:string;currency:string;receivable_account_id:string;revenue_account_id:string;tax_account_id:string|null;source:string};
const serviceFields=['chart_id','currency','receivable_account_id','revenue_account_id','output_tax_account_id'] as const;
/** The original independently reviewed Sales intent is an owned reference,
 * not a Sales purchase or an authority inferred from another product. */
export async function approvedSalesPostingEffectiveService(database:SqlDatabase,companyId:string){const effective=await commerceFinanceJoinedFacts(database).readCommerceSettings1({companyId});return effective?Object.fromEntries(serviceFields.map(field=>[field,effective[field]??null])):null;}
export async function approvedSalesPostingDefaults(database:SqlDatabase,companyId:string){
 const [editions,effective]=await Promise.all([
  nativeFinanceReadAll<Edition>('finance_rd_approved_sales_defaults',[companyId],database),
  commerceFinanceJoinedFacts(database).readCommerceSettings1({companyId}),
 ]);
 const defaults=editions.results.find(row=>row.id===effective?.approved_sales_defaults_id&&row.status==='approved')??null;
 return {editions:editions.results,defaults,expectedSalesDefaults:defaults?{id:defaults.id,version:Number(defaults.version)}:null,service:effective?Object.fromEntries(serviceFields.map(field=>[field,effective[field]??null])):null,defaultsBlocked:!defaults&&editions.results.some(row=>row.status==='approved'),image:JSON.stringify(editions.results.map(row=>row.source))};
}
/** A reviewed null VAT remains null in the original effective reader. The
 * genuine nine-role mapping still retains its own non-null VAT account. */
export function approvedSalesPostingDefaultMatches(defaults:Edition|null,input:CommercePostingSetupConfiguration){return !defaults||input.chartId===defaults.chart_id&&input.currency===defaults.currency&&input.receivableAccountId===defaults.receivable_account_id&&input.revenueAccountId===defaults.revenue_account_id&&(defaults.tax_account_id===null||input.outputTaxAccountId===defaults.tax_account_id);}
