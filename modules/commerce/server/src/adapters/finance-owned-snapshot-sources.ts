import "server-only";
import {nativeCommerceReadPlan} from "./native-commerce-read";
/** Closed native projections with explicit owned columns for named Finance reads
 * (`commerce_rd_dedupe_*` in `native_commerce_read_sql.rs`,
 * retire.commerce.next-read-family-22): the exact texts the retired dedupe
 * helpers rendered. Each kind is planned once through the owner command-plan
 * route and cached; a rejected plan evicts so the next call retries. The
 * consumer retains its supplied transaction and one-statement snapshot; this
 * contract accepts no table name, predicate, SQL, or query from a caller. */
const cache=new Map<string,Promise<string>>();
function planCached(kind:string):Promise<string>{
let sql=cache.get(kind);
if(!sql){sql=nativeCommerceReadPlan(kind,[]).then(plan=>plan.sql);sql.catch(()=>cache.delete(kind));cache.set(kind,sql);}
return sql;
}
export async function financeOwnedSnapshotSources(){
const [orders,lines,fulfillmentsCompletion,returns,settings,warehouses]=await Promise.all([
planCached("commerce_rd_dedupe_orders"),
planCached("commerce_rd_dedupe_fulfillment_lines"),
planCached("commerce_rd_dedupe_fulfillments_with_completion"),
planCached("commerce_rd_dedupe_returns"),
planCached("commerce_rd_dedupe_settings"),
planCached("commerce_rd_dedupe_warehouses"),
]);
const ordersFromO=`FROM (${orders}) o`;
const fulfillmentLinesJoinFl=`JOIN (${lines}) fl`;
const fulfillmentsFromF=`FROM (${fulfillmentsCompletion}) f`;
const ordersJoinO=`JOIN (${orders}) o`;
const returnsFromR=`FROM (${returns}) r`;
const returnsJoinR=`JOIN (${returns}) r`;
const returnsFromNamed=`FROM (${returns}) commerce_returns`;
return {
  "commerce_facts_commerce_orders_o_from": ordersFromO,
  "commerce_facts_commerce_fulfillment_lines_fl_join": fulfillmentLinesJoinFl,
  "commerce_facts_commerce_fulfillments_f_from": fulfillmentsFromF,
  "commerce_goods_accounting_facts_commerce_fulfillment_lines_fl_join": fulfillmentLinesJoinFl,
  "commerce_goods_accounting_facts_commerce_orders_o_join": ordersJoinO,
  "commerce_goods_accounting_facts_commerce_fulfillments_f_from": fulfillmentsFromF,
  "commerce_joined_facts_commerce_settings_s_from": `FROM (${settings}) s`,
  "commerce_joined_facts_commerce_warehouses_w_join": `JOIN (${warehouses}) w`,
  "commerce_joined_facts_commerce_orders_o_from": ordersFromO,
  "commerce_joined_facts_commerce_fulfillments_f_from": fulfillmentsFromF,
  "commerce_joined_facts_commerce_returns_r_from": returnsFromR,
  "commerce_joined_facts_commerce_orders_o_join": ordersJoinO,
  "commerce_return_accounting_facts_commerce_returns_r_from": returnsFromR,
  "finance_history_commerce_returns_r_from": returnsFromR,
  "finance_tax_register_commerce_returns_r_join": returnsJoinR,
  "finance_tax_register_commerce_returns_r_from": returnsFromR,
  "finance_tax_register_commerce_returns_from": returnsFromNamed,
  "finance_commerce_returns_from": returnsFromNamed,
  "refunds_commerce_returns_r_join": returnsJoinR,
  "supplier_bill_draft_void_commerce_fulfillments_f_join": `JOIN (${fulfillmentsCompletion}) f`,
} as const;}
