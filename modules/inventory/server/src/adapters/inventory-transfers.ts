/**
 * Read-only warehouse-transfer compatibility surface.
 *
 * Transfer create/revision, submit, post, reject and cancel now belong to the
 * native command mount (`modules/inventory/server/src/public/transfers.rs` +
 * composition); every write entry point fails closed with
 * `NATIVE_INVENTORY_TRANSFER_REQUIRED`. Transfer list and detail reads are
 * served only by the mounted native owner routes; this module keeps the current
 * options/detail-assembly reads and pure permission helpers so workplaces,
 * projections, flow access and records can open a Transfer.
 */
import {requireTransferPurchasedRead} from "@erpx/inventory-server/adapters/transfer-purchases";
import {readListPageRows} from "@erpx/work-projection-server/public/list-page";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {canReadCounts} from '@erpx/inventory-server/domain/counts';
import {transferSchema,transferActionSchema,canPrepareTransfers,canEditTransfer,canReviewTransfer,type TransferRow} from '@erpx/inventory-server/domain/transfers';
import {inventoryTransferSources as commerceSources} from '@erpx/commerce-server/public/inventory-transfers-sources';
import {inventoryTransferSources as workflowSources} from '@erpx/workflow-server/public/inventory-transfers-sources';
import {nativeTransferList} from './native-transfer-list-read';
import {nativeTransferDetail} from './native-transfer-detail-read';
import {nativeInventoryReadAll} from './native-inventory-read';
export {transferSchema,transferActionSchema,canPrepareTransfers,canEditTransfer,canReviewTransfer} from '@erpx/inventory-server/domain/transfers';
export type {TransferRow} from '@erpx/inventory-server/domain/transfers';
type TransferCommandResult={id:string;status:string;version:number};
async function exposed<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
function readable(actor:WorkContext){if(!canReadCounts(actor))throw new BusinessRuleError(403,"INVENTORY_SCOPE_REQUIRED","An inventory or finance assignment is required.");}
/** The transfer list and detail SQL authorities were deleted; the mounted native owner routes are the only authorities. */
export async function transfersPage(actor:WorkContext,query:{q?:string;status?:string;cursor?:string}){readable(actor);const {write}=await holdingResources(actor.holdingId);await requireTransferPurchasedRead(write,actor);
  const rows=await nativeTransferList(actor),status=query.status??'',q=(query.q??'').toLowerCase();
  const filtered=(rows as (TransferRow&{id:string;page_key:string})[]).filter(row=>(!status||String(row.status)===status)&&(!q||[row.number,row.reason,row.source_warehouse_name,row.target_warehouse_name].map(v=>String(v??'')).join(' ').toLowerCase().includes(q))).map(row=>({...row,id:String(row.id),page_key:String(row.updated_at??'')}));
  return exposed(()=>readListPageRows<TransferRow&{id:string;page_key:string}>({scope:[actor.companyId,actor.branchId,'transfers',query.q??'',query.status??''],cursor:query.cursor,descending:true},async({cursor,descending,limit})=>{
    const ordered=[...filtered].sort((a,b)=>descending?b.page_key.localeCompare(a.page_key)||b.id.localeCompare(a.id):a.page_key.localeCompare(b.page_key)||a.id.localeCompare(b.id));
    const page=cursor?ordered.filter(row=>descending?row.page_key<cursor.key||(row.page_key===cursor.key&&row.id<cursor.id):row.page_key>cursor.key||(row.page_key===cursor.key&&row.id>cursor.id)):ordered;
    return page.slice(0,limit);
  }));}
/** Sole transfer-detail authority: the mounted native owner route executes the
 *  full row statement. Callers (including Workflow flow access) use the native
 *  port without injecting a SQL unit, so no caller can read the detail row off
 *  its own transaction. A missing native target fails closed with 503. */
export async function getTransfer(actor:WorkContext,id:string){readable(actor);const {write}=await holdingResources(actor.holdingId);await requireTransferPurchasedRead(write,actor,{kind:"transfer",id});return exposed(async()=>{const row=await nativeTransferDetail(actor,id);if(!row)throw new BusinessRuleError(404,"TRANSFER_NOT_FOUND","Transfer not found in this workspace.");return row;});}
export async function transferOptions(actor:WorkContext){requirePermission(actor,"inventory.prepare");readable(actor);const {write}=await holdingResources(actor.holdingId);await requireTransferPurchasedRead(write,actor);return exposed(async()=>{const commerce=commerceSources(write);const[warehouses,stock,lots]=await Promise.all([commerce.activeWarehouses(actor.companyId),commerce.availableStock(actor.companyId,actor.branchId,actor.branchId),nativeInventoryReadAll<TransferRow>('inventory_rd_transfer_option_lots',[actor.companyId,actor.branchId,actor.branchId],write)]);return {warehouses:warehouses.results,sources:warehouses.results.filter(w=>!actor.branchId||actor.branchId===w.branch_id),stock:stock.results,lots:lots.results};});}
export async function transferDetail(actor:WorkContext,id:string){return exposed(async()=>{const transfer=await getTransfer(actor,id);const {write}=await holdingResources(actor.holdingId);const workflow=workflowSources(write);const[lines,allocations,decisions,history]=await Promise.all([
 nativeInventoryReadAll<TransferRow>('inventory_rd_transfer_detail_lines',[transfer.source_warehouse_id,id],write),
 nativeInventoryReadAll<TransferRow>('inventory_rd_transfer_detail_allocations',[transfer.source_warehouse_id,id],write),
 nativeInventoryReadAll<TransferRow>('inventory_rd_transfer_detail_decisions',[actor.companyId,id],write),
 workflow.transferHistory(actor.companyId,id)]);return {transfer,lines:lines.results,allocations:allocations.results,decisions:decisions.results,history:history.results};});}
/** Writers are native-only. These retained names fail closed instead of returning to SQL effects. */
export async function saveTransfer(..._input:unknown[]):Promise<TransferCommandResult>{void _input;throw new ApiError(503,'NATIVE_INVENTORY_TRANSFER_REQUIRED','The native warehouse transfer command is required.');}
export async function transitionTransfer(..._input:unknown[]):Promise<TransferCommandResult>{void _input;throw new ApiError(503,'NATIVE_INVENTORY_TRANSFER_REQUIRED','The native warehouse transfer command is required.');}
