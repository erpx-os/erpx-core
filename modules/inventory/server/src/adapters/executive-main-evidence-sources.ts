import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { AvailableStockEvidenceRow, InventoryShortageEvidenceRow, InventoryMovementEvidenceRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
import {nativeInventoryReadFirst,nativeInventoryReadAll} from './native-inventory-read';
export function executiveMainEvidenceSources(db: SqlDatabase) {
    return { async factsSearchAvailableStockEvidence(input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "available-stock";
            cursor?: string | undefined;
        }, actor: WorkContext, cursor: {
            warehouseId: string;
            productId: string;
        } | null): Promise<{
            rows: AvailableStockEvidenceRow[];
        }> {
            const query = input.query || null;
            const rows = (await nativeInventoryReadAll<AvailableStockEvidenceRow>('inventory_rd_executive_available_stock_search',[
                actor.companyId, actor.branchId, actor.branchId,
                query, query, query, query,
                cursor ? 'cursor' : null, cursor?.warehouseId ?? null, cursor?.productId ?? null,
                input.limit + 1,
            ],db)).results;
            return { rows };
        }, async factsReadAvailableStockEvidence(actor: WorkContext, ids: {
            warehouseId: string;
            productId: string;
        }): Promise<{
            row: AvailableStockEvidenceRow | null;
        }> {
            const row = await nativeInventoryReadFirst<AvailableStockEvidenceRow>('inventory_rd_executive_available_stock_point',[actor.companyId, actor.branchId, actor.branchId, ids.warehouseId, ids.productId],db);
            return { row };
        }, async factsSearchInventoryShortageEvidence(input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "inventory-shortages";
            cursor?: string | undefined;
        }, actor: WorkContext, cursor: {
            warehouseId: string;
            productId: string;
        } | null): Promise<{
            rows: InventoryShortageEvidenceRow[];
        }> {
            const query = input.query || null;
            const rows = (await nativeInventoryReadAll<InventoryShortageEvidenceRow>('inventory_rd_executive_inventory_shortage_search',[
                actor.companyId, actor.branchId, actor.branchId,
                query, query, query, query,
                cursor ? 'cursor' : null, cursor?.warehouseId ?? null, cursor?.productId ?? null,
                input.limit + 1,
            ],db)).results;
            return { rows };
        }, async factsReadInventoryShortageEvidence(actor: WorkContext, ids: {
            warehouseId: string;
            productId: string;
        }): Promise<{
            row: InventoryShortageEvidenceRow | null;
        }> {
            const row = await nativeInventoryReadFirst<InventoryShortageEvidenceRow>('inventory_rd_executive_inventory_shortage_point',[actor.companyId, actor.branchId, actor.branchId, ids.warehouseId, ids.productId],db);
            return { row };
        }, async factsSearchStockedLocationEvidence(input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "inventory";
            cursor?: string | undefined;
        }, actor: WorkContext, cursor: {
            warehouseId: string;
            productId: string;
        } | null): Promise<{
            rows: AvailableStockEvidenceRow[];
        }> {
            const query = input.query || null;
            const rows = (await nativeInventoryReadAll<AvailableStockEvidenceRow>('inventory_rd_executive_stocked_location_search',[
                actor.companyId,
                query, query, query, query,
                cursor ? 'cursor' : null, cursor?.warehouseId ?? null, cursor?.productId ?? null,
                input.limit + 1,
            ],db)).results;
            return { rows };
        }, async factsReadStockedLocationEvidence(actor: WorkContext, ids: {
            warehouseId: string;
            productId: string;
        }): Promise<{
            row: AvailableStockEvidenceRow | null;
        }> {
            const row = await nativeInventoryReadFirst<AvailableStockEvidenceRow>('inventory_rd_executive_stocked_location_point',[actor.companyId, ids.warehouseId, ids.productId],db);
            return { row };
        }, async factsSearchInventoryMovementEvidence(input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "inventory-movements";
            cursor?: string | undefined;
        }, actor: WorkContext, cursor: {
            movementDate: string;
            id: string;
        } | null): Promise<{
            rows: InventoryMovementEvidenceRow[];
        }> {
            const query = input.query || null;
            const rows = (await nativeInventoryReadAll<InventoryMovementEvidenceRow>('inventory_rd_executive_inventory_movement_search',[
                actor.companyId,
                actor.branchId, actor.branchId,
                input.filters.from, input.filters.to,
                query, query, query, query, query, query,
                cursor ? 'cursor' : null, cursor?.movementDate ?? null, cursor?.id ?? null,
                input.limit + 1,
            ],db)).results;
            return { rows };
        }, async factsReadInventoryMovementEvidence(actor: WorkContext, filters: {
            from: string;
            to: string;
            currency: string;
        }, ids: {
            movementId: string;
        }): Promise<{
            row: InventoryMovementEvidenceRow | null;
        }> {
            const row = await nativeInventoryReadFirst<InventoryMovementEvidenceRow>('inventory_rd_executive_inventory_movement_point',[actor.companyId, actor.branchId, actor.branchId, filters.from, filters.to, ids.movementId],db);
            return { row };
        } };
}
