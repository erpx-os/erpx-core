import 'server-only';
import {nativeCommerceReadPlan} from "./native-commerce-read";
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot.
 * The inner projection is the native `commerce_rd_dedupe_fulfillments` fragment
 * (retire.commerce.next-read-family-22), planned once through the owner
 * command-plan route and cached; a rejected plan evicts so the next call retries. */
const cache=new Map<string,Promise<string>>();
function planCached(kind:string):Promise<string>{
let sql=cache.get(kind);
if(!sql){sql=nativeCommerceReadPlan(kind,[]).then(plan=>plan.sql);sql.catch(()=>cache.delete(kind));cache.set(kind,sql);}
return sql;
}
export async function workflowFinalOwnerProjections(){
const fulfillments=await planCached("commerce_rd_dedupe_fulfillments");
return {
  "flow_routing_commerce_fulfillments_f_from": `FROM (${fulfillments}) f`
} as const;}
