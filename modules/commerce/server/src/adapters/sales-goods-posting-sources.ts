import {nativeCommerceReadPlan} from "./native-commerce-read";
/** Sales-goods posting fulfillment source over the native
 * `commerce_rd_dedupe_sales_fulfillment_from` tail fragment
 * (retire.commerce.next-read-family-22): the exact render the retired dedupe
 * tail composed. The tail kind is planned once through the owner command-plan
 * route and cached; a rejected plan evicts so the next call retries. */
let cache:Promise<string>|undefined;
export function salesGoodsPostingFulfillmentSources():Promise<string>{
if(!cache){cache=nativeCommerceReadPlan("commerce_rd_dedupe_sales_fulfillment_from",[]).then(plan=>`SELECT f.id,f.invoice_id,o.company_id ${plan.sql}`);cache.catch(()=>{cache=undefined;});}
return cache;
}
