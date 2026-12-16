import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeInventoryStatement } from '@erpx/inventory-ui/public/native/native-inventory-command';
import type {Row} from "@erpx/commerce-server/public/commerce-contracts";
import {nativeInventoryGuard,nativeInventoryReadAll,nativeInventoryReadFirst} from './native-inventory-read';
export function CommerceInventoryFacts(db:SqlDatabase){return {
 /** Owner-native read: planned by `RD_COMMERCE_STOCK_RESERVATIONS` and executed
  * on the caller's unit; this module carries no SQL for it. */
 readInventoryActiveReservations1:(facts:{companyId:string;branchId:string | null;branchId2:string | null;})=>nativeInventoryReadAll<Row>('inventory_rd_commerce_stock_reservations',[facts.companyId,facts.branchId,facts.branchId2],db),
 /** Owner-native read: planned by `RD_COMMERCE_LEDGER_HEAD` and executed on the
  * caller's unit; this module carries no SQL for it. */
 readInventoryLedger1:(facts:{companyId:string;branchId:string | null;branchId2:string | null;})=>nativeInventoryReadAll<Row>('inventory_rd_commerce_ledger_head',[facts.companyId,facts.branchId,facts.branchId2],db),
 /** Owner-native read: planned by `RD_COMMERCE_ORDER_LINE_STOCK` and executed
  * on the caller's unit; this module carries no SQL for it. */
 readInventoryActiveReservations2:(facts:{id:string;})=>nativeInventoryReadAll<Row>('inventory_rd_commerce_order_line_stock',[facts.id],db),
 /** Owner-native read: planned by `RD_COMMERCE_ORDER_RESERVATIONS` and executed
  * on the caller's unit; this module carries no SQL for it. */
 readInventoryOrderReservations1:(facts:{id:string;})=>nativeInventoryReadAll<Row>('inventory_rd_commerce_order_reservations',[facts.id],db),
 /** Owner-native read: planned by `RD_COMMERCE_LOT_AVAILABILITY` and executed
  * on the caller's unit; this module carries no SQL for it. */
 readInventoryQualityHolds1:(facts:{id:string;warehouse_id:string | number | null;})=>nativeInventoryReadAll<Row>('inventory_rd_commerce_lot_availability',[facts.id,facts.warehouse_id],db),
 /** Owner-native read: planned by `RD_COMMERCE_QUALITY_HOLD_LINES` and executed
  * on the caller's unit; this module carries no SQL for it. */
 readInventoryQualityHolds2:(facts:{id:string;})=>nativeInventoryReadAll<Row>('inventory_rd_commerce_quality_hold_lines',[facts.id],db),
 prepareInventoryOrderReservations1:(facts:{fact0:string;id:string | number | null;warehouse_id:string | number | null;product_id:string | number | null;qty:number;expiresAt:number;userId:string;reason:string;now:number;})=>nativeInventoryStatement('inventory_stmt_1', { now: Date.now() }).bind(facts.fact0,facts.id,facts.warehouse_id,facts.product_id,facts.qty,facts.expiresAt,facts.userId,facts.reason,facts.now),
 /** Owner-native read: planned by `RD_ORDER_RESERVATIONS_BY_LINE` and executed
  * on the caller's unit; this module carries no SQL for it. */
 readInventoryOrderReservations2:(facts:{id:string | number | null;})=>nativeInventoryReadAll<Row>('inventory_rd_order_reservations_by_line',[facts.id],db),
 prepareInventoryOrderReservations2:(facts:{n:number;reason:string;id:string | number | null;})=>nativeInventoryStatement('inventory_stmt_2', { now: Date.now() }).bind(facts.n,facts.reason,facts.id),
 /** Owner-native read: planned by `RD_FULFILLMENT_LOT_ALLOCATION` and executed
  * on the caller's unit; this module carries no SQL for it. */
 readInventoryFulfillmentLotAllocations1:(facts:{id:string | number | null;lotId:string;})=>nativeInventoryReadFirst<Row>('inventory_rd_fulfillment_lot_allocation',[facts.id,facts.lotId],db),
 /** Owner-native read: planned by `RD_LOT_BALANCE_BY_LOT_WAREHOUSE` and executed
  * on the caller's unit; this module carries no SQL for it. */
 readInventoryLotBalances1:(facts:{lotId:string;warehouse_id:string | number | null;})=>nativeInventoryReadFirst<Row>('inventory_rd_lot_balance_by_lot_warehouse',[facts.lotId,facts.warehouse_id],db),
 prepareInventoryLotBalances1:(facts:{lot_id:string | number | null;warehouse_id:string | number | null;quantity_milli:string | number | null;value_minor:string | number | null;})=>nativeInventoryStatement('inventory_stmt_3', { now: Date.now() }).bind(facts.lot_id,facts.warehouse_id,facts.quantity_milli,facts.value_minor),
 prepareInventoryLots1:(facts:{lot_id:string | number | null;})=>nativeInventoryStatement('inventory_stmt_4', { now: Date.now() }).bind(facts.lot_id),
 prepareInventoryLotBalances2:(facts:{quantity_milli:string | number | null;value_minor:string | number | null;lot_id:string | number | null;warehouse_id:string | number | null;})=>nativeInventoryStatement('inventory_stmt_5', { now: Date.now() }).bind(facts.quantity_milli,facts.value_minor,facts.lot_id,facts.warehouse_id),
 prepareInventoryLots2:(facts:{lot_id:string | number | null;lot_id2:string | number | null;})=>nativeInventoryStatement('inventory_stmt_6', { now: Date.now() }).bind(facts.lot_id,facts.lot_id2),
 prepareInventoryLotMoves1:(facts:{fact0:string;lot_id:string | number | null;warehouse_id:string | number | null;kind:string | number | null;fact4:string;fact5:string | number | null;fact6:string | number | null;return_date:string | number | null;userId:string;now:number;})=>nativeInventoryStatement('inventory_stmt_7', { now: Date.now() }).bind(facts.fact0,facts.lot_id,facts.warehouse_id,facts.kind,facts.fact4,facts.fact5,facts.fact6,facts.return_date,facts.userId,facts.now),
 prepareInventoryOrderReservations3:(facts:{id:string;})=>nativeInventoryStatement('inventory_stmt_8', { now: Date.now() }).bind(facts.id),
 /** Owner-native read: planned by `RD_IN_TRANSIT_CURRENCY_TOTALS` and executed
  * on the caller's unit; this module carries no SQL for it. */
 readInventoryInTransit1:(facts:{companyId:string;branchId:string | null;branchId2:string | null;branchId3:string | null;})=>nativeInventoryReadAll<Row>('inventory_rd_in_transit_currency_totals',[facts.companyId,facts.branchId,facts.branchId2,facts.branchId3],db),
 /** Owner-native guards: planned by the guard registry and executed on the
  * caller's unit; this module carries no SQL for them. */
 guardRule9:(facts:{key:string;guardId:string;values:(string | number | null)[];})=>nativeInventoryGuard('inventory_guard_no_later_ledger_movement',facts.key,facts.guardId,facts.values),
 guardRule11:(facts:{key:string;guardId:string;values:(string | number | null)[];})=>nativeInventoryGuard('inventory_guard_no_lot_balance',facts.key,facts.guardId,facts.values),
 guardRule12:(facts:{key:string;guardId:string;values:(string | number | null)[];})=>nativeInventoryGuard('inventory_guard_lot_balance_tuple',facts.key,facts.guardId,facts.values),
};}
