import "server-only";
import {COMMERCE_FULFILLMENT_LINES_SQL,COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL,COMMERCE_ORDERS_SQL,COMMERCE_RETURNS_SQL,COMMERCE_SETTINGS_SQL,COMMERCE_WAREHOUSES_SQL} from "./projection-source-dedupe-sql";
/** Closed native projections with explicit owned columns for named Finance reads.
 * The consumer retains its supplied transaction and one-statement snapshot;
 * this contract accepts no table name, predicate, SQL, or query from a caller.
 * Inner SELECTs are the canonical projection-source-dedupe-sql texts composed
 * verbatim; every render stays byte-identical to its retired literal. */
export function financeOwnedSnapshotSources(){const ordersFromO=`FROM (${COMMERCE_ORDERS_SQL}) o`;
const fulfillmentLinesJoinFl=`JOIN (${COMMERCE_FULFILLMENT_LINES_SQL}) fl`;
const fulfillmentsFromF=`FROM (${COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL}) f`;
const ordersJoinO=`JOIN (${COMMERCE_ORDERS_SQL}) o`;
const returnsFromR=`FROM (${COMMERCE_RETURNS_SQL}) r`;
const returnsJoinR=`JOIN (${COMMERCE_RETURNS_SQL}) r`;
const returnsFromNamed=`FROM (${COMMERCE_RETURNS_SQL}) commerce_returns`;
return {
  "commerce_facts_commerce_orders_o_from": ordersFromO,
  "commerce_facts_commerce_fulfillment_lines_fl_join": fulfillmentLinesJoinFl,
  "commerce_facts_commerce_fulfillments_f_from": fulfillmentsFromF,
  "commerce_goods_accounting_facts_commerce_fulfillment_lines_fl_join": fulfillmentLinesJoinFl,
  "commerce_goods_accounting_facts_commerce_orders_o_join": ordersJoinO,
  "commerce_goods_accounting_facts_commerce_fulfillments_f_from": fulfillmentsFromF,
  "commerce_joined_facts_commerce_settings_s_from": `FROM (${COMMERCE_SETTINGS_SQL}) s`,
  "commerce_joined_facts_commerce_warehouses_w_join": `JOIN (${COMMERCE_WAREHOUSES_SQL}) w`,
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
  "supplier_bill_draft_void_commerce_fulfillments_f_join": `JOIN (${COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL}) f`,
} as const;}
