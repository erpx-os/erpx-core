import { financePosFacts } from '@erpx/collaboration-server/public/native/native-finance-pos-facts';
import "server-only";
import { nativeFinanceReadAll, nativeFinanceReadFirst } from './native-finance-read';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
type PosRow = Record<string,string|number|boolean|null>;
export function PosDayFinanceFacts(db:SqlDatabase){return {
readFinanceParties1:(facts:{party_id:string | number | true;company_id:string | number | boolean | null;})=>nativeFinanceReadFirst<PosRow>('finance_rd_pos_party_contact_by_id',[facts.party_id,facts.company_id],db),
readFinanceParties2:async(facts:{companyId:string;q:string;pattern:string;pattern2:string;pattern3:string;})=>(await nativeFinanceReadAll<PosRow>('finance_rd_pos_customer_search',[facts.companyId,facts.q,facts.pattern,facts.pattern2,facts.pattern3],db)).results,
readFinanceParties3:(facts:{companyId:string;name:string;fact2:string;fact3:string;email:string;email2:string;})=>nativeFinanceReadFirst<PosRow>('finance_rd_pos_customer_by_contact',[facts.companyId,facts.name,facts.fact2,facts.fact3,facts.email,facts.email2],db),
writeFinanceParties1:(facts:{customer:`${string}-${string}-${string}-${string}-${string}`;companyId:string;fact2:string;name:string;currency:string | number | boolean | null;fact5:string | null;fact6:string | null;fact7:string;fact8:number;fact9:number;})=>financePosFacts(db,facts.companyId).party({customer:facts.customer,companyId:facts.companyId,code:facts.fact2,name:facts.name,currency:facts.currency,phone:facts.fact5,email:facts.fact6,addressJson:facts.fact7,createdAt:facts.fact8,updatedAt:facts.fact9}).then(s=>s.run()),
readFinanceJournals1:async(facts:{company:string;date:string;branch:string;})=>(await nativeFinanceReadAll<PosRow>('finance_rd_pos_day_journals',[facts.company,facts.date,facts.branch],db)).results,
readFinanceJournalLines1:(facts:{company:string;date:string;branch:string;})=>nativeFinanceReadFirst<PosRow>('finance_rd_pos_day_cogs_net',[facts.company,facts.date,facts.branch],db),
readFinanceJournalLines2:(facts:{company:string;date:string;branch:string;})=>nativeFinanceReadFirst<PosRow>('finance_rd_pos_day_waste_net',[facts.company,facts.date,facts.branch],db),
readFinanceJournalLines3:(facts:{company:string;})=>nativeFinanceReadFirst<PosRow>('finance_rd_pos_day_stripe_base_net',[facts.company],db)
};}
