/**
 * In-unit generic stock-count reads for owner adapters that already hold
 * the Holding transaction, plus the native-command stubs.
 *
 * Generic GET list/page/detail/options now belong to the native read mount
 * (`GET /stock-counts`, `GET /stock-counts/page`, `GET /stock-counts/{id}`;
 * TS transport in `./native-count-read`), and draft create/revision and
 * every transition belong to the native command mount. This module keeps
 * only the in-transaction Count reads the initial-physical transitions
 * compose, so no HTTP-scoped TypeScript GET fallback remains.
 */
import {nativeInventoryReadAll,nativeInventoryReadFirst} from './native-inventory-read';
import {nativeCountCommandSave,nativeCountCommandTransition} from './native-count-command';
import {readLane17CountRows,LANE17_RD_COUNT_LOT_LINES} from './native-lane-17/client';

import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {CountRow} from '@erpx/inventory-server/domain/counts';
export {countSchema,countActionSchema,canReadCounts,canPrepareCounts,canApproveCounts,canEditCount,canReviewCount} from '@erpx/inventory-server/domain/counts';
export type {CountRow} from '@erpx/inventory-server/domain/counts';
import {inventoryCountSources as owner0} from '@erpx/workflow-server/public/inventory-counts-sources';
import {inventoryCountSources as owner1} from '@erpx/commerce-server/public/inventory-counts-sources';
import {inventoryCountSources as owner2} from '@erpx/finance-server/public/inventory-counts-sources';
function repository(db:SqlDatabase){
 return {
 async scopedCount(id:string,companyId:string,branchId:string | null,branchId2:string | null){return nativeInventoryReadFirst<CountRow>('inventory_rd_count_scoped',[id,companyId,branchId,branchId2],db);},
 async countLines(warehouse_id:string | number | null,id:string){return nativeInventoryReadAll<CountRow>('inventory_rd_count_lines',[warehouse_id,id],db);},
 async countLotLines(warehouse_id:string | number | null,id:string,actor:WorkContext){return readLane17CountRows<CountRow>(LANE17_RD_COUNT_LOT_LINES,[warehouse_id,id],actor);},
 async countDecisions(companyId:string,id:string){return nativeInventoryReadAll<CountRow>('inventory_rd_count_decisions',[companyId,id],db);},
 ...owner0(db),...owner1(db),...owner2(db)};
}
/** In-unit reads for owner adapters that already hold the Holding transaction. */
export async function readCountDetail(database:SqlDatabase,actor:WorkContext,id:string){
 const count=await repository(database).scopedCount(id,actor.companyId,actor.branchId,actor.branchId);
 if(!count)throw new ApiError(404,"COUNT_NOT_FOUND","Stock count not found in your workspace.");
 const [lines,lotLines,history,decisions]=await Promise.all([repository(database).countLines(count.warehouse_id,id),repository(database).countLotLines(count.warehouse_id,id,actor),repository(database).countHistory(actor.companyId,id),repository(database).countDecisions(actor.companyId,id)]);
 return {count,lines:lines.results,lotLines,history:history.results,decisions:decisions.results};
}
export async function readScopedCount(database:SqlDatabase,actor:WorkContext,id:string){
 const count=await repository(database).scopedCount(id,actor.companyId,actor.branchId,actor.branchId);
 if(!count)throw new ApiError(404,"COUNT_NOT_FOUND","Stock count not found in your workspace.");
 return count;
}
/** Native command only: the composition mount owns create/revision/transition. */
type CountCommandResult={id:string;status:string;version:number;journalId?:string|null};
export async function saveCount(actor:WorkContext,id:string|null,input:unknown,key:string):Promise<CountCommandResult>{return nativeCountCommandSave(actor,id,input,key);}
export async function transitionCount(actor:WorkContext,id:string,action:string,input:unknown,key:string):Promise<CountCommandResult>{return nativeCountCommandTransition(actor,id,action,input,key);}
