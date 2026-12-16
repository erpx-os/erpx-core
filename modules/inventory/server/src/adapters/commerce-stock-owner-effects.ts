import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {run} from '@erpx/platform-runtime-server/public/runtime/sql';
import { nativeInventoryStatement } from '@erpx/inventory-ui/public/native/native-inventory-command';
import { nativeInventoryReadAll } from './native-inventory-read';
/**
 * Branded stock-write descriptor. With a caller unit (withContext.db) the
 * planned statement executes on that unit via the inventory command-plan
 * route, so stock effects commit or roll back atomically with the caller's
 * transaction (receipt/outbox included). Without a caller unit it falls
 * back to the HTTP native-command execution, preserving prior behavior.
 */
function stockStatement(kind: string, _context?: { now?: number }) {
  const values: unknown[] = [];
  const descriptor: any = {
    __nativeWrite: true,
    kind,
    values,
    context: undefined,
    withContext(context: any) { descriptor.context = context; return descriptor; },
    bind(...extra: unknown[]) { values.push(...extra); return descriptor; },
    async run() {
      const ctx = descriptor.context;
      if (ctx?.db) return nativeInventoryReadAll(kind, values.slice(), ctx.db);
      return nativeInventoryStatement(kind, { now: Date.now() }).bind(...values).run();
    },
    async first(column?: string) {
      const result = await descriptor.run();
      const row = result.results[0] as Record<string, unknown> | undefined;
      if (!row) return null;
      return column ? (row[column] ?? null) : row;
    },
    async all() { return descriptor.run(); },
    async raw() { return [] as unknown[]; },
  };
  return descriptor;
}
export function commerceCommerceStockEffects(db:SqlDatabase){return {prepareCommerceStock1: (facts: {
            fact0: string | number | null;
            fact1: string | number | null;
            warehouse_id: string | number | null;
            product_id: string | number | null;
        }) => stockStatement('inventory_stmt_9', { now: Date.now() }).bind(facts.fact0, facts.fact1, facts.warehouse_id, facts.product_id),
prepareCommerceStock2: (facts: {
            warehouse_id: string | number | null;
            product_id: string | number | null;
        }) => stockStatement('inventory_stmt_10', { now: Date.now() }).bind(facts.warehouse_id, facts.product_id),
prepareCommerceStock3: (facts: {
            fact0: number;
            fact1: number;
            warehouse_id: string | number | null;
            product_id: string | number | null;
        }) => stockStatement('inventory_stmt_9', { now: Date.now() }).bind(facts.fact0, facts.fact1, facts.warehouse_id, facts.product_id),
prepareCommerceStockMoves1: (facts: {
            fact0: string;
            warehouse_id: string | number | null;
            product_id: string | number | null;
            fulfillment: string;
            fact4: number;
            fact5: number;
            fact6: number;
        }) => stockStatement('inventory_stmt_11', { now: Date.now() }).bind(facts.fact0, facts.warehouse_id, facts.product_id, facts.fulfillment, facts.fact4, facts.fact5, facts.fact6)};}
export function commerceInventoryConsumptionSourcesStockEffects(db:SqlDatabase){return {prepareStockConsumption(quantityMilli: number, value: number, warehouseId: string, productId: string) { return stockStatement('inventory_stmt_12', { now: Date.now() }).bind(quantityMilli, value, warehouseId, productId); }};}
export function commerceInventoryCountsSourcesStockEffects(db:SqlDatabase){return {prepareStock(warehouse_id: string | number | null, product_id: string | number | null) { return stockStatement('inventory_stmt_10', { now: Date.now() }).bind(warehouse_id, product_id); },
prepareCountedStock(counted_quantity_milli: string | number | null, counted_value_minor: string | number | null, warehouse_id: string | number | null, product_id: string | number | null) { return stockStatement('inventory_stmt_13', { now: Date.now() }).bind(counted_quantity_milli, counted_value_minor, warehouse_id, product_id); }};}
export function commerceInventoryTransfersSourcesStockEffects(db:SqlDatabase){return {prepareTargetStock(target_warehouse_id: string | number | null, product_id: string | number | null) { return stockStatement('inventory_stmt_10', { now: Date.now() }).bind(target_warehouse_id, product_id); },
prepareSourceStockTransfer(quantity_milli: string | number | null, value_minor: string | number | null, source_warehouse_id: string | number | null, product_id: string | number | null) { return stockStatement('inventory_stmt_12', { now: Date.now() }).bind(quantity_milli, value_minor, source_warehouse_id, product_id); },
prepareTargetStockTransfer(targetQty: number, targetValue: number, target_warehouse_id: string | number | null, product_id: string | number | null) { return stockStatement('inventory_stmt_13', { now: Date.now() }).bind(targetQty, targetValue, target_warehouse_id, product_id); }};}
export function commerceInventoryTransitSourcesStockEffects(db:SqlDatabase){return {prepareDispatchStock(quantity_milli: string | number | null, value_minor: string | number | null, source_warehouse_id: string | number | null, product_id: string | number | null) { return stockStatement('inventory_stmt_12', { now: Date.now() }).bind(quantity_milli, value_minor, source_warehouse_id, product_id); },
prepareTargetStock(target_warehouse_id: string | number | null, product_id: string | number | null) { return stockStatement('inventory_stmt_10', { now: Date.now() }).bind(target_warehouse_id, product_id); },
prepareReceiveStock(qty: number, value: number, target_warehouse_id: string | number | null, product_id: string | number | null) { return stockStatement('inventory_stmt_9', { now: Date.now() }).bind(qty, value, target_warehouse_id, product_id); }};}
export function commercePmsCommandFactsStockEffects(db:SqlDatabase){return {updateCommerceStock: (facts: {
            q: number;
            cost: number;
            warehouseId: string;
            productId: string;
        }) => stockStatement('inventory_stmt_12', { now: Date.now() }).bind(facts.q, facts.cost, facts.warehouseId, facts.productId).run()};}
export function commercePosCoreFactsStockEffects(db:SqlDatabase){return {writeCommerceStock1: (facts: {
            quantityMilli: number;
            value: number;
            warehouse_id: string | number | boolean | null;
            productId: string;
        }) => stockStatement('inventory_stmt_12', { now: Date.now() }).bind(facts.quantityMilli, facts.value, facts.warehouse_id, facts.productId).run(),
writeCommerceStock2: (facts: {
            quantity_milli: string | number | boolean | null;
            cost: number;
            warehouse_id: string | number | boolean | null;
            product_id: string | number | boolean | null;
        }) => stockStatement('inventory_stmt_9', { now: Date.now() }).bind(facts.quantity_milli, facts.cost, facts.warehouse_id, facts.product_id).run(),
writeCommerceStock4: (facts: {
            quantityMilli: number;
            restoredCost: number;
            warehouse_id: string | number | boolean | null;
            product_id: string | number | boolean | null;
        }) => stockStatement('inventory_stmt_9', { now: Date.now() }).bind(facts.quantityMilli, facts.restoredCost, facts.warehouse_id, facts.product_id).run()};}
export function commerceProductionCommandSourcesStockEffects(db:SqlDatabase){return {prepareStockIssue(amount: number, value: number, warehouse_id: string | number | null, product_id: string | number | null) {
            return stockStatement('inventory_stmt_12', { now: Date.now() })
                .bind(amount, value, warehouse_id, product_id);
        },
prepareOutputStock(warehouse_id: string | number | null, output_product_id: string | number | null, output: number, total: number) {
            return stockStatement('inventory_stmt_15', { now: Date.now() })
                .bind(warehouse_id, output_product_id, output, total);
        }};}
