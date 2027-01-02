import {requireTransferPurchasedRead,transferSourceAccess} from "@erpx/inventory-server/adapters/transfer-purchases";
import 'server-only';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {TransferRow as Row} from "@erpx/inventory-server/public/inventory-transfers";

import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {transitWorkItem} from '@erpx/inventory-server/domain/transit';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {createInventoryTransitReadApplication,type InventoryTransitReadRepository} from '@erpx/inventory-server/application/transit';
import {nativeInventoryReadAll,nativeInventoryReadFirst,type InventoryActor} from './native-inventory-read';
import {inventoryTransitSources} from '@erpx/finance-server/public/inventory-transit-sources';
async function exposed<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
function application(db:SqlDatabase,actor?:InventoryActor){
const {postingPeriods,lossAccounts}=inventoryTransitSources(db);
const repository:InventoryTransitReadRepository={async scopedTransit(id:string,companyId:string,branchId:string | null,branchId2:string | null,branchId3:string | null){try{return await nativeInventoryReadFirst<Row>('inventory_rd_transit_scoped',[id,companyId,branchId,branchId2,branchId3],db,actor);}catch(error){if(error instanceof ApiError&&error.status===503&&error.code==='INVENTORY_ACTOR_COMPANY_UNRESOLVED')return null;throw error;}},
async transits(companyId:string,branchId:string | null,branchId2:string | null,branchId3:string | null){return nativeInventoryReadAll<Row>('inventory_rd_transit_list',[companyId,branchId,branchId2,branchId3],db,actor);},
async transitLines(id:string){return nativeInventoryReadAll<Row>('inventory_rd_transit_lines',[id],db,actor);},
/** Owner-native read: planned by `RD_TRANSIT_DETAIL_LOTS` and executed on the
 * caller's unit; this module carries no SQL for it. */
async transitLots(id:string){return nativeInventoryReadAll<Row>('inventory_rd_transit_detail_lots',[id],db,actor);},
/** Owner-native read: planned by `RD_TRANSIT_EVENTS_WITH_RESOLUTION` and executed
 * on the caller's unit; this module carries no SQL for it. */
async transitEvents(id:string){return nativeInventoryReadAll<Row>('inventory_rd_transit_events_with_resolution',[id],db,actor);},
postingPeriods,
lossAccounts,
};
return createInventoryTransitReadApplication(repository,(actor,permission)=>{
  try{return requirePermission(actor,permission);}
  catch(error){if(error instanceof ApiError)throw new BusinessRuleError(error.status,error.code,error.message);throw error;}
});
}
export async function getTransit(a:WorkContext,id:string){const {write:db}=await holdingResources(a.holdingId);await requireTransferPurchasedRead(db,a,{kind:"transit",id});return exposed(()=>application(db,a).getTransit(a,id));}
export async function listTransit(a:WorkContext){const {write:db}=await holdingResources(a.holdingId);await requireTransferPurchasedRead(db,a);return exposed(()=>application(db,a).listTransit(a));}
export async function transitDetail(a:WorkContext,id:string){const {write:db}=await holdingResources(a.holdingId);await requireTransferPurchasedRead(db,a,{kind:"transit",id});return exposed(()=>application(db,a).transitDetail(a,id));}
export async function transitWork(a:WorkContext){if(!hasPermission(a,"inventory.read")||a.departmentId)return [];const {write:db}=await holdingResources(a.holdingId),access=await transferSourceAccess(db,a);if(access&&!access.history)return [];const rows=await exposed(()=>application(db,a).listTransit(a));return rows.map(row=>transitWorkItem(a,row,access));}
