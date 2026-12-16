import "server-only";
import {nativeInventoryReadPlan} from './native-inventory-read';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
/** Native-planned Commerce inventory page fragments. The Rust registry owns
 * the byte-identical stock/movements statements; the caller splices the
 * planned fragment into its list-page wrapper on its own unit with the same
 * three scoped binds. No statement text remains in TypeScript. */
export const commerceInventoryPageSources={stock:async(db:SqlDatabase,branchArgs:Array<string|null>)=>{const planned=await nativeInventoryReadPlan('inventory_rd_commerce_stock_page',branchArgs,db);return {sql:planned.sql,args:planned.values.length?[...planned.values]:branchArgs};},movements:async(db:SqlDatabase,branchArgs:Array<string|null>,movementCursor:string|undefined,movementScope:Array<string|null>)=>{const planned=await nativeInventoryReadPlan('inventory_rd_commerce_movements_page',branchArgs,db);return {sql:planned.sql,args:planned.values.length?[...planned.values]:branchArgs,descending:true,cursor:movementCursor,scope:movementScope};}};
