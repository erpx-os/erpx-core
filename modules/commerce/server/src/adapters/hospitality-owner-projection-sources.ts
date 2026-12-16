import "server-only";
import {nativeCommerceReadPlan} from "./native-commerce-read";
import {COMMERCE_LOCK_WAREHOUSE_PRODUCT_SHARE,nativeCommerceLockContract} from "./native-commerce-lock";
/** Closed owner projections for hospitality, Files and Runtime native joins
 * (`commerce_rd_dedupe_*` in `native_commerce_read_sql.rs`,
 * retire.commerce.next-read-family-22): the exact texts the retired dedupe
 * helpers rendered. Each kind is planned once through the owner command-plan
 * route and cached; a rejected plan evicts so the next call retries. Callers
 * retain original guards, filters and binds in one supplied
 * statement/transaction. No SQL or table input is accepted. */
const cache=new Map<string,Promise<string>>();
function planCached(kind:string):Promise<string>{
let sql=cache.get(kind);
if(!sql){sql=nativeCommerceReadPlan(kind,[]).then(plan=>plan.sql);sql.catch(()=>cache.delete(kind));cache.set(kind,sql);}
return sql;
}
export async function hospitalityOwnerProjectionSources(){
const [evidence,orders,products,settings,warehouses]=await Promise.all([
planCached("commerce_rd_dedupe_fulfillment_evidence"),
planCached("commerce_rd_dedupe_orders"),
planCached("commerce_rd_dedupe_products"),
planCached("commerce_rd_dedupe_settings"),
planCached("commerce_rd_dedupe_warehouses"),
]);
return {
  commerce_fulfillment_evidence: evidence,
  commerce_orders: orders,
  commerce_products: products,
  commerce_settings: settings,
  commerce_warehouses: warehouses,
} as const;
}

/** Query-free source lease for actual hospitality Stock ownership joins. */
export function hospitalitySettlementReferenceReadLocks(database:import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_WAREHOUSE_PRODUCT_SHARE,database);}
