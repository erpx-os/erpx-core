import "server-only";
import {nativeCommerceReadPlan} from "./native-commerce-read";
/** Closed native projections for commercial owner joins
 * (`commerce_rd_dedupe_*` in `native_commerce_read_sql.rs`,
 * retire.commerce.next-read-family-22): the exact texts the retired dedupe
 * helpers rendered. Each kind is planned once through the owner command-plan
 * route and cached; a rejected plan evicts so the next call retries. Callers
 * retain their original scope/authority filters and execute the composed
 * statement in their supplied transaction. No SQL or relation name is
 * accepted from a caller. */
const cache=new Map<string,Promise<string>>();
function planCached(kind:string):Promise<string>{
let sql=cache.get(kind);
if(!sql){sql=nativeCommerceReadPlan(kind,[]).then(plan=>plan.sql);sql.catch(()=>cache.delete(kind));cache.set(kind,sql);}
return sql;
}
export async function commercialOwnerProjectionSources(){
const [fulfillments,orders,products,returns,settings,warehouses]=await Promise.all([
planCached("commerce_rd_dedupe_fulfillments"),
planCached("commerce_rd_dedupe_orders"),
planCached("commerce_rd_dedupe_products"),
planCached("commerce_rd_dedupe_returns"),
planCached("commerce_rd_dedupe_settings"),
planCached("commerce_rd_dedupe_warehouses"),
]);
return {
  commerce_fulfillments: fulfillments,
  commerce_orders: orders,
  commerce_products: products,
  commerce_returns: returns,
  commerce_settings: settings,
  commerce_warehouses: warehouses,
} as const;
}
