import {nativeCommerceReadPlan} from "./native-commerce-read";
/** Sales-goods posting fulfillment source: the Rust-owned fragment
 * `commerce_rd_sales_goods_posting_sources` (`native_commerce_read_sql.rs`,
 * retire.commerce.next-read-family-25) is the exact composition the retired
 * TypeScript head rendered over the dedupe tail. Planned once through the
 * owner command-plan route and cached; a rejected plan evicts so the next
 * call retries. */
let cache:Promise<string>|undefined;
export function salesGoodsPostingFulfillmentSources():Promise<string>{
if(!cache){cache=nativeCommerceReadPlan("commerce_rd_sales_goods_posting_sources",[]).then(plan=>plan.sql);cache.catch(()=>{cache=undefined;});}
return cache;
}
