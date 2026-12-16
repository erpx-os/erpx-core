import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from "@erpx/commerce-server/public/commerce-contracts";
import {nativeInventoryGuard,nativeInventoryReadAll} from './native-inventory-read';
export function commerceInventoryJoinedFacts(db:SqlDatabase){return {
readCommerceReturnLotAllocations1: (facts: {
            id: string;
        }) => nativeInventoryReadAll<Row>('inventory_rd_commerce_return_allocations_returned',[facts.id],db),
readCommerceReturnLotAllocations2: (facts: {
            id: string;
        }) => nativeInventoryReadAll<Row>('inventory_rd_commerce_return_allocations_order',[facts.id],db),
readCommerceReturnLotAllocations4: (facts: {
            id: string | number | null;
        }) => nativeInventoryReadAll<Row>('inventory_rd_commerce_return_allocations_line',[facts.id],db),
guardRule2: (facts: {
            key: string;
            guardId: string;
            values: (string | number | null)[];
        }) => nativeInventoryGuard('inventory_guard_commerce_order_line_available',facts.key,facts.guardId,facts.values)
};}
