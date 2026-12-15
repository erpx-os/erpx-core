import {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import {serviceInitialPhysicalStockMarkedRows,serviceInitialPhysicalStockCountSourceRows} from '@erpx/inventory-server/adapters/service-initial-physical-stock-count-source-sql';
import {posInitialPhysicalStockMarkedRows,posInitialPhysicalStockCountSourceRows} from '@erpx/inventory-server/adapters/pos-initial-physical-stock-count-source-sql';
import {manufacturingInitialPhysicalStockMarkedRows,manufacturingInitialPhysicalStockCountSourceRows} from '@erpx/inventory-server/adapters/manufacturing-initial-physical-stock-count-source-sql';
import {initialPhysicalStockMarkedRows,initialPhysicalStockCountSourceRows} from '@erpx/inventory-server/adapters/initial-physical-stock-count-source-sql';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {packageClockSql} from "@erpx/commercial-server/public/purchased-capability-sql";
import {countSourcePurchasePredicate} from "@erpx/inventory-server/adapters/count-record-purchases";
import {countSourceAccess} from "@erpx/inventory-server/adapters/count-purchases";
const qualitySources={inventory_counts_inventory_quality_holds_from:`FROM (SELECT "id", "company_id", "branch_id", "warehouse_id", "product_id", "reason", "due_date", "status", "created_by", "last_inspector", "last_result", "released_by", "release_reason", "released_at", "version", "created_at", "updated_at", "cancel_requested_by", "cancel_reason", "cancelled_by", "cancelled_at", "lot_id", "held_quantity_milli", "source_type", "source_id", "disposition_kind", "disposition_reason", "disposition_requested_by", "disposition_count_id", "disposed_by", "disposed_at", "spec_id", "spec_version", "quantity_scope", "disposition_quantity_milli" FROM inventory_quality_holds) inventory_quality_holds`} as const;
import {inventoryCountEffects} from '../inventory-count-effects-fixture';
import {inventoryReadProjection as inventorycommerceProjection} from '@erpx/commerce-server/public/inventory-read-projections';
import {inventoryReadProjection as inventoryfinanceProjection} from '@erpx/finance-server/public/inventory-read-projections';
import {inventoryReadProjection as inventorypeople_payrollProjection} from '@erpx/people-payroll-server/public/inventory-read-projections';
import {readListPage} from "@erpx/work-projection-server/public/list-page";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";

import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import {z} from "zod";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {holdingResources} from "@erpx/platform-runtime-server/public/runtime";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {nativeWorkflowCommit,replayCommand} from "@erpx/workflow-server/public/commands";
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';

import {sha256} from "@erpx/platform-runtime-server/public/crypto";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {prepareBusinessEvidence} from "@erpx/records-server/public/business-evidence";
import {BusinessRuleError,type Clock,type IdentifierSource} from '@erpx/platform-shared-server/index';import type {ListPage} from '@erpx/work-projection-server/public/list-page';import {decimalToMinor,minorToDecimal} from "@erpx/finance-ui/lib/finance-money";import {scaledAmount} from "@erpx/commerce-ui/lib/commerce-math";import {countSchema,countActionSchema,canReadCounts,canPrepareCounts,canApproveCounts,canEditCount,canReviewCount,type CountRow} from '@erpx/inventory-server/domain/counts';export {countSchema,countActionSchema,canReadCounts,canPrepareCounts,canApproveCounts,canEditCount,canReviewCount};export type {CountRow} from '@erpx/inventory-server/domain/counts';
import {inventoryCountSources as owner0} from '@erpx/workflow-server/public/inventory-counts-sources';
import {inventoryCountSources as owner1} from '@erpx/commerce-server/public/inventory-counts-sources';
import {inventoryCountSources as owner2} from '@erpx/finance-server/public/inventory-counts-sources';
import {inventoryCountSources as owner3} from './collaboration-count-notices';
import {requireCountPurchasedRead,withCountPurchasedCommand} from '@erpx/inventory-server/adapters/count-purchases';
import {serviceCountPersistedMarker} from '@erpx/inventory-server/adapters/service-initial-physical-stock-count-source';
/**
 * Local oracle copy of the retired Inventory counts application factory
 * (OC738): byte-identical to the former owner application/counts.ts deleted
 * in 58dac1c709 (production counts are native; the adapter now fails closed
 * with NATIVE_INVENTORY_COUNT_REQUIRED). PreparedCountLot, formerly exported
 * by domain/counts, is defined locally with its former shape.
 */
export type PreparedCountLot={id:string;countLineId:string;sourceLotId:string|null;resultLotId:string;trackingMode:"lot"|"serial";lotCode:string|null;serialNumber:string|null;manufacturedDate:string|null;expiryDate:string|null;snapshotQuantity:number;snapshotValue:number;snapshotVersion:number;countedQuantity:number;countedValue:number;unitCost:number|null};
export interface InventoryCountRepository<Effect>{counts(companyId:string,branchId:string | null,branchId2:string | null):Promise<{results:CountRow[]}>;
readPage(actor:WorkContext,query:{q?:string;status?:string;cursor?:string}):Promise<ListPage<CountRow&{id:string;page_key:string}>>;
scopedCount(id:string,companyId:string,branchId:string | null,branchId2:string | null):Promise<CountRow|null>;
countLines(warehouse_id:string | number | null,id:string):Promise<{results:CountRow[]}>;
countLotLines(warehouse_id:string | number | null,id:string):Promise<{results:CountRow[]}>;
countHistory(companyId:string,id:string):Promise<{results:CountRow[]}>;
countDecisions(companyId:string,id:string):Promise<{results:CountRow[]}>;
activeWarehouses(companyId:string,branchId:string | null,branchId2:string | null):Promise<{results:CountRow[]}>;
activeProducts(companyId:string):Promise<{results:CountRow[]}>;
stockOptions(companyId:string,branchId:string | null,branchId2:string | null):Promise<{results:CountRow[]}>;
lotOptions(companyId:string,branchId:string | null,branchId2:string | null):Promise<{results:CountRow[]}>;
functionalCurrency(companyId:string):Promise<{currency:string}|null>;
guardCountVersion(key:string,value:"count-version",id:string | number | null,company_id:string | number | null,version:number,statuses:string[]):Effect;
guardAbsentStock(key:string,value:string,warehouse:string | number | null,product_id:string | number | null):Effect;
guardStockSnapshot(key:string,value:string,warehouse:string | number | null,product_id:string | number | null,snapshot_version:string | number | null,snapshot_quantity_milli:string | number | null,snapshot_value_minor:string | number | null):Effect;
activeWarehouse(warehouseId:string,companyId:string,branchId:string | null,branchId2:string | null):Promise<CountRow|null>;
activeProduct(productId:string,companyId:string):Promise<CountRow|null>;
currentStock(id:string | number | null,productId:string):Promise<CountRow|null>;
currentProductLots(companyId:string,productId:string,id:string | number | null):Promise<{results:CountRow[]}>;
guardProductVersion(key:string,value:string,productId:string,version:string | number | null):Effect;
guardMovementDate(key:string,value:string,id:string | number | null,productId:string,countDate:string):Effect;
guardWarehouseVersion(key:string,value:"warehouse",id:string | number | null,version:string | number | null):Effect;
prepareCountRevision(countDate:string,reason:string,value:number,userId:string,now:number,record:string):Effect;
clearCountLots(record:string):Effect;
clearCountLines(record:string):Effect;
prepareCount(record:string,companyId:string,branch_id:string | number | null,id:string | number | null,value:string,countDate:string,reason:string,value2:number,userId:string,userId2:string,now:number,now2:number):Effect;
prepareCountLine(id:string | number | null,record:string,product_id:string | number | null,product_version:string | number | null,description:string | number | null,unit:string | number | null,snapshot_quantity_milli:string | number | null,snapshot_value_minor:string | number | null,snapshot_version:string | number | null,counted_quantity_milli:string | number | null,counted_value_minor:string | number | null,unit_cost_minor:string | number | null,ordinal:string | number | null):Effect;
prepareCountLotLine(id:string,countLineId:string,sourceLotId:string | null,resultLotId:string,trackingMode:"lot" | "serial",lotCode:string | null,serialNumber:string | null,manufacturedDate:string | null,expiryDate:string | null,snapshotQuantity:number,snapshotValue:number,snapshotVersion:number,countedQuantity:number,countedValue:number,unitCost:number | null):Effect;
qualityHold(quality_hold_id:string | number,companyId:string):Promise<CountRow|null>;
guardWarehouseActive(key:string,value:"warehouse",warehouse_id:string | number | null,companyId:string):Effect;
guardReviewProductVersion(key:string,value:string,product_id:string | number | null,product_version:string | number | null):Effect;
guardCountLotSnapshot(key:string,value:string,source_lot_id:string | number,warehouse_id:string | number | null,snapshot_version:string | number | null,snapshot_quantity_milli:string | number | null,snapshot_value_minor:string | number | null):Effect;
guardNewLotIdentity(key:string,value:string,result_lot_id:string | number | null,companyId:string,product_id:string | number | null,lot_code:string | number | null,serial_number:string | number | null):Effect;
variancePostingConfig(companyId:string):Promise<CountRow|null>;
postingPeriods(companyId:string,count_date:string | number | null,count_date2:string | number | null):Promise<{results:CountRow[]}>;
guardQualityDisposition(key:string,value:"quality-disposition",id:string | number | null,companyId:string,id2:string,dispositionQuantity:number,heldQuantity:number):Effect;
guardRemainingHoldUnique(key:string,value:"quality-remaining-hold",remainingHoldId:string):Effect;
prepareRemainingHold(remainingHoldId:string,company_id:string | number | null,branch_id:string | number | null,warehouse_id:string | number | null,product_id:string | number | null,value:string,due_date:string | number | null,created_by:string | number | null,now:number,now2:number,lot_id:string | number | null,remainingQuantity:number,source_type:string | number | null,remainingSourceId:string | null,spec_id:string | number | null,spec_version:string | number | null,value2:"partial"):Effect;
prepareRemainingHoldNotice(value:string,company_id:string | number | null,remainingHoldId:string,now:number,company_id2:string | number | null,branch_id:string | number | null,now2:number):Effect;
prepareQualityDisposal(userId:string,now:number,now2:number,id:string | number | null):Effect;
guardPostingMovementDate(key:string,value:string,warehouse_id:string | number | null,product_id:string | number | null,count_date:string | number | null):Effect;
prepareStock(warehouse_id:string | number | null,product_id:string | number | null):Effect;
prepareCountedStock(counted_quantity_milli:string | number | null,counted_value_minor:string | number | null,warehouse_id:string | number | null,product_id:string | number | null):Effect;
prepareAdjustmentMove(value:string,id:string,warehouse_id:string | number | null,product_id:string | number | null,qty:number,value2:number,count_date:string | number | null,now:number):Effect;
prepareCountedLotBalance(counted_quantity_milli:string | number | null,counted_value_minor:string | number | null,source_lot_id:string | number,warehouse_id:string | number | null):Effect;
prepareCountedLotStatus(counted_quantity_milli:string | number | null,source_lot_id:string | number):Effect;
prepareFoundLot(result_lot_id:string | number | null,companyId:string,product_id:string | number | null,tracking_mode:string | number | null,lot_code:string | number | null,serial_number:string | number | null,manufactured_date:string | number | null,expiry_date:string | number | null,value:"active",userId:string,now:number):Effect;
prepareFoundLotBalance(result_lot_id:string | number | null,warehouse_id:string | number | null,counted_quantity_milli:string | number | null,counted_value_minor:string | number | null):Effect;
prepareAdjustmentLotMove(value:string,result_lot_id:string | number | null,warehouse_id:string | number | null,value2:"stock_count",value3:string,lotQty:number,lotValue:number,count_date:string | number | null,userId:string,now:number):Effect;
prepareScrappedLot(lot_id:string | number,lot_id2:string | number):Effect;
guardOpenPeriod(key:string,value:"open-period",id:string | number | null):Effect;
prepareCountDecision(status:"submitted" | "posted" | "approved" | "rejected" | "cancelled",value:string | null,action:"submit" | "reject" | "cancel" | "approve" | "post",userId:string,action2:"submit" | "reject" | "cancel" | "approve" | "post",now:number,action3:"submit" | "reject" | "cancel" | "approve" | "post",now2:number,journalId:string | null,now3:number,id:string):Effect;
prepareQualityRejection(now:number,id:string | number | null,id2:string):Effect;
prepareQualityRejectionEvent(value:string,id:string | number | null,id2:string,userId:string,version:string | number | null,reason:string | undefined,now:number):Effect;
prepareQualityPostEvent(value:string,id:string | number | null,id2:string,userId:string,version:string | number | null,reason:string | undefined,now:number):Effect;
prepareQualityRequesterNotice(value:string,companyId:string,disposition_requested_by:string | number | null,value2:"quality_hold",id:string | number | null,value3:number,value4:"Quality scrap posted with inventory and accounting evidence",now:number):Effect;
prepareDecisionHistory(value:string,id:string,key:string,action:"reject" | "cancel" | "approve" | "post",userId:string,expectedVersion:number,reason:string | undefined,now:number):Effect;
prepareDecisionEvidence(value:string,key:string,id:string,operation:string,userId:string,assignmentId:string,expectedVersion:number,value2:string,now:number):Effect;}
export interface InventoryCountCommands<Effect>{replay<Result=Record<string,unknown>>(actor:WorkContext,key:string,operation:string,id:string,input:unknown):Promise<Result|null>;commit<Result>(actor:WorkContext,key:string,operation:string,input:unknown,id:string,version:number,result:Result,effects:Effect[]):Promise<Result>;}
export interface InventoryCountPorts<Effect>{repository:InventoryCountRepository<Effect>;clock:Clock;identifiers:IdentifierSource;hash(value:string):Promise<string>;commands:InventoryCountCommands<Effect>;requirePermission(actor:WorkContext,permission:string):WorkContext;prepareJournal(actor:WorkContext,input:Parameters<typeof prepareJournal>[2],key:string,status:Parameters<typeof prepareJournal>[4]):Promise<{result:{id:string};steps:Effect[]}>;prepareEvidence(actor:WorkContext,input:Parameters<typeof prepareBusinessEvidence>[2]):Promise<{guards:Effect[];steps:Effect[]}|null>;}
export function createInventoryCountApplication<Effect>(ports:InventoryCountPorts<Effect>){const r=ports.repository;function readable(actor:WorkContext){if(!canReadCounts(actor))throw new BusinessRuleError(403,"INVENTORY_SCOPE_REQUIRED","Use a branch or holding inventory or finance assignment.");}
async function listCounts(actor:WorkContext){
  readable(actor);
  return (await r.counts(actor.companyId,actor.branchId,actor.branchId)).results;
}
async function countsPage(actor:WorkContext,query:{q?:string;status?:string;cursor?:string}) {
  readable(actor);
  return r.readPage(actor,query);
}
async function getCount(actor:WorkContext,id:string){
  readable(actor);
  const row=await r.scopedCount(id,actor.companyId,actor.branchId,actor.branchId);
  if(!row)throw new BusinessRuleError(404,"COUNT_NOT_FOUND","Stock count not found in your workspace.");return row;
}
async function countDetail(actor:WorkContext,id:string){
  const count=await getCount(actor,id);
  const [lines,lotLines,history,decisions]=await Promise.all([
    r.countLines(count.warehouse_id,id),
    r.countLotLines(count.warehouse_id,id),
    r.countHistory(actor.companyId,id),
    r.countDecisions(actor.companyId,id),
  ]);return {count,lines:lines.results,lotLines:lotLines.results,history:history.results,decisions:decisions.results};
}
async function countOptions(actor:WorkContext){
  actor = ports.requirePermission(actor,"inventory.prepare");

  readable(actor);
  const [warehouses,products,stock,lots,settings]=await Promise.all([
    r.activeWarehouses(actor.companyId,actor.branchId,actor.branchId),
    r.activeProducts(actor.companyId),
    r.stockOptions(actor.companyId,actor.branchId,actor.branchId),
    r.lotOptions(actor.companyId,actor.branchId,actor.branchId),
    r.functionalCurrency(actor.companyId),
  ]);return {warehouses:warehouses.results,products:products.results,stock:stock.results,lots:lots.results,currency:settings?.currency??""};
}
function countGuard(key:string,row:CountRow,version:number,statuses:string[]){return r.guardCountVersion(key,"count-version",row.id,row.company_id,version,statuses);}
function stockGuard(key:string,index:number,warehouse:CountRow[string],line:CountRow){
  return Number(line.snapshot_version)===0?r.guardAbsentStock(key,`stock-${index}`,warehouse,line.product_id):r.guardStockSnapshot(key,`stock-${index}`,warehouse,line.product_id,line.snapshot_version,line.snapshot_quantity_milli,line.snapshot_value_minor);
}
async function saveCount(actor:WorkContext,id:string|null,input:z.infer<typeof countSchema>,key:string){
  actor = ports.requirePermission(actor,"inventory.prepare");
  input=countSchema.parse(input);

  if(!canPrepareCounts(actor))throw new BusinessRuleError(403,"COUNT_PREPARER_REQUIRED","An inventory operator must prepare the physical count.");
  const record=id??`count-${key}`,operation=id?"inventory.count.update":"inventory.count.create";
  const prior=await ports.commands.replay(actor,key,operation,record,input);if(prior)return prior;
  const current=id?await getCount(actor,id):null;if(current&&!canEditCount(actor,current))throw new BusinessRuleError(403,"COUNT_LOCKED","Only the preparer can edit a draft or returned count.");
  if(current&&current.warehouse_id!==input.warehouseId)throw new BusinessRuleError(422,"WAREHOUSE_LOCKED","Create a separate count for another warehouse.");
  if(new Set(input.lines.map(l=>l.productId)).size!==input.lines.length)throw new BusinessRuleError(422,"DUPLICATE_PRODUCT","Count each product once.");
  const warehouse=await r.activeWarehouse(input.warehouseId,actor.companyId,actor.branchId,actor.branchId);
  if(!warehouse)throw new BusinessRuleError(422,"WAREHOUSE_INVALID","Choose an active warehouse in your scope.");
  const lines:CountRow[]=[],lotsByLine=new Map<string,PreparedCountLot[]>(),steps:Effect[]=[];
  for(const [index,item] of input.lines.entries()){
    const product=await r.activeProduct(item.productId,actor.companyId);if(!product)throw new BusinessRuleError(422,"PRODUCT_INVALID","Choose an active stock item in this company.");
    const stock=await r.currentStock(warehouse.id,item.productId);
    const qty=decimalToMinor(item.countedQuantity,3),oldQty=Number(stock?.quantity_milli??0),oldValue=Number(stock?.value_minor??0),unitCost=item.unitCost?decimalToMinor(item.unitCost):null,tracking=String(product.tracking_mode??"none");
    const preparedLots:PreparedCountLot[]=[];
    let value:number;
    if(tracking==="none"){
      if(item.allocations.length)throw new BusinessRuleError(422,"LOT_ALLOCATION_NOT_ALLOWED","Lot allocations are only valid for tracked products.");
      if(oldQty===0&&qty>0&&(!unitCost||unitCost<=0))throw new BusinessRuleError(422,"VALUATION_REQUIRED","Enter a verified unit cost when counting stock without an existing valuation.");
      value=qty===0?0:oldQty>0?scaledAmount(oldValue,qty,oldQty):scaledAmount(unitCost!,qty,1000);
    }else{
      const current=(await r.currentProductLots(actor.companyId,item.productId,warehouse.id)).results;
      const currentById=new Map(current.map(l=>[String(l.id),l])),seen=new Set<string>(),identities=new Set<string>();
      for(const [lotIndex,allocation] of item.allocations.entries()){
        const counted=decimalToMinor(allocation.countedQuantity,3),source=allocation.lotId?currentById.get(allocation.lotId):undefined;
        if(allocation.lotId&&!source)throw new BusinessRuleError(422,"COUNT_LOT_INVALID","Choose a current lot or serial from this warehouse.");
        if(source&&!seen.add(String(source.id)))throw new BusinessRuleError(422,"DUPLICATE_COUNT_LOT","Count each lot or serial once.");
        const lotCode=tracking==="lot"?String(source?.lot_code??allocation.lotCode??"").trim():null,serial=tracking==="serial"?String(source?.serial_number??allocation.serialNumber??"").trim():null;
        if(!lotCode&&!serial)throw new BusinessRuleError(422,"TRACKING_IDENTITY_REQUIRED",tracking==="serial"?"Enter the serial number found during the count.":"Enter the lot code found during the count.");
        const identity=`${tracking}:${lotCode??serial}`.toLowerCase();if(identities.has(identity))throw new BusinessRuleError(422,"DUPLICATE_TRACKING_IDENTITY","Each lot code or serial number may appear once per product.");identities.add(identity);
        if(tracking==="serial"&&![0,1000].includes(counted))throw new BusinessRuleError(422,"SERIAL_QUANTITY_INVALID","Each serial number must be counted as zero or one unit.");
        const snapshotQty=Number(source?.quantity_milli??0),snapshotValue=Number(source?.value_minor??0),newUnitCost=allocation.unitCost?decimalToMinor(allocation.unitCost):null;
        if(!source&&counted===0)throw new BusinessRuleError(422,"FOUND_LOT_QUANTITY_REQUIRED","A newly found lot or serial must have a positive counted quantity.");
        if(!source&&(!newUnitCost||newUnitCost<=0))throw new BusinessRuleError(422,"VALUATION_REQUIRED","Enter a verified unit cost for a newly found lot or serial.");
        const countedValue=counted===0?0:source?scaledAmount(snapshotValue,counted,snapshotQty):scaledAmount(newUnitCost!,counted,1000);
        if(counted>0&&countedValue===0)throw new BusinessRuleError(422,"ZERO_VALUATION","A positive lot count requires a positive inventory valuation.");
        const resultLotId=source?String(source.id):`lot-${(await ports.hash(`${actor.companyId}:${item.productId}:${identity}`)).slice(0,32)}`;
        preparedLots.push({id:`${record}-${index}-lot-${lotIndex}`,countLineId:`${record}-${index}`,sourceLotId:source?String(source.id):null,resultLotId,trackingMode:tracking as "lot"|"serial",lotCode,serialNumber:serial,manufacturedDate:source?.manufactured_date?String(source.manufactured_date):allocation.manufacturedDate||null,expiryDate:source?.expiry_date?String(source.expiry_date):allocation.expiryDate||null,snapshotQuantity:snapshotQty,snapshotValue,snapshotVersion:Number(source?.balance_version??0),countedQuantity:counted,countedValue,unitCost:source?null:newUnitCost});
      }
      if(current.some(l=>!seen.has(String(l.id))))throw new BusinessRuleError(422,"COUNT_LOT_MISSING","Count every current lot or serial, including zero when it is missing physically.");
      if(preparedLots.reduce((sum,l)=>sum+l.countedQuantity,0)!==qty)throw new BusinessRuleError(422,"COUNT_LOT_TOTAL_MISMATCH","The lot or serial quantities must equal the product count.");
      value=preparedLots.reduce((sum,l)=>sum+l.countedValue,0);
    }
    if(qty>0&&value===0)throw new BusinessRuleError(422,"ZERO_VALUATION","A positive count requires a positive inventory valuation.");
    const line:CountRow={id:`${record}-${index}`,product_id:item.productId,product_version:product.version,description:product.name,unit:product.unit,tracking_mode:tracking,snapshot_quantity_milli:oldQty,snapshot_value_minor:oldValue,snapshot_version:stock?.version??0,counted_quantity_milli:qty,counted_value_minor:value,unit_cost_minor:tracking==="none"&&oldQty===0?unitCost:null,ordinal:index};lines.push(line);lotsByLine.set(String(line.id),preparedLots);
    steps.push(stockGuard(key,index,warehouse.id,line),r.guardProductVersion(key,`product-${index}`,item.productId,product.version),r.guardMovementDate(key,`date-${index}`,warehouse.id,item.productId,input.countDate));
  }
  const net=lines.reduce((s,l)=>s+BigInt(Number(l.counted_value_minor)-Number(l.snapshot_value_minor)),BigInt(0));if(net>BigInt(Number.MAX_SAFE_INTEGER)||net< -BigInt(Number.MAX_SAFE_INTEGER))throw new BusinessRuleError(422,"VALUE_OVERFLOW","Stock count value exceeds supported precision.");
  const now=ports.clock.now(),version=current?Number(input.expectedVersion??0)+1:1;
  steps.push(r.guardWarehouseVersion(key,"warehouse",warehouse.id,warehouse.version));
  if(current)steps.push(countGuard(key,current,input.expectedVersion??0,["draft","rejected"]),r.prepareCountRevision(input.countDate,input.reason,Number(net),actor.userId,now,record),r.clearCountLots(record),r.clearCountLines(record));
  else steps.push(r.prepareCount(record,actor.companyId,warehouse.branch_id,warehouse.id,`COUNT-${(await ports.hash(record)).slice(0,16).toUpperCase()}`,input.countDate,input.reason,Number(net),actor.userId,actor.userId,now,now));
  for(const l of lines){
    steps.push(r.prepareCountLine(l.id,record,l.product_id,l.product_version,l.description,l.unit,l.snapshot_quantity_milli,l.snapshot_value_minor,l.snapshot_version,l.counted_quantity_milli,l.counted_value_minor,l.unit_cost_minor,l.ordinal));
    for(const lot of lotsByLine.get(String(l.id))??[])steps.push(r.prepareCountLotLine(lot.id,lot.countLineId,lot.sourceLotId,lot.resultLotId,lot.trackingMode,lot.lotCode,lot.serialNumber,lot.manufacturedDate,lot.expiryDate,lot.snapshotQuantity,lot.snapshotValue,lot.snapshotVersion,lot.countedQuantity,lot.countedValue,lot.unitCost));
  }
  return ports.commands.commit(actor,key,operation,input,record,version,{id:record,status:"draft",version},steps);
}
async function transitionCount(actor:WorkContext,id:string,action:"submit"|"reject"|"cancel"|"approve"|"post",input:z.infer<typeof countActionSchema>,key:string){
  input=countActionSchema.parse(input);
  actor = ports.requirePermission(actor,action === "post" || action === "approve" || action === "reject" ? "inventory.approve" : "inventory.prepare");
  const operation=`inventory.count.${action}`,prior=await ports.commands.replay(actor,key,operation,id,input);if(prior)return prior;
  const {count,lines,lotLines}=await countDetail(actor,id),review=action==="post"||action==="approve"||action==="reject";
  const qualityHold=count.quality_hold_id?await r.qualityHold(count.quality_hold_id,actor.companyId):null;
  if(count.quality_hold_id&&!qualityHold)throw new BusinessRuleError(409,"QUALITY_HOLD_MISSING","The linked quality hold is unavailable.");
  if(review?!canReviewCount(actor,count):!canEditCount(actor,count))throw new BusinessRuleError(403,"COUNT_ACTION_FORBIDDEN",review?"An independent holding finance approver must review a submitted stock count.":"Only the preparer can submit or cancel an editable count.");
  if(action!=="submit"&&input.attachmentSetIds.length)throw new BusinessRuleError(422,"ATTACHMENT_ACTION_INVALID","Count sheets and photos are bound when the preparer submits the count.");
  if(action!=="submit"&&!input.reason)throw new BusinessRuleError(422,"REASON_REQUIRED","Record the reason for this decision.");
  const status=action==="submit"?"submitted":action==="post"?"posted":action==="approve"?"approved":action==="reject"?"rejected":"cancelled",now=ports.clock.now();
  const steps=[countGuard(key,count,input.expectedVersion,action==="post"?["approved"]:action==="approve"?["submitted"]:review?["submitted","approved"]:["draft","rejected"])];let journalId:string|null=null,remainingHoldSteps:Effect[]=[];
  const attachmentBinding=action==="submit"?await ports.prepareEvidence(actor,{attachmentSetIds:input.attachmentSetIds,targetTypes:["stock_count","inventory_stock_count"],bindingType:"stock_count_submission",contexts:["count_sheet","count_photo","count_evidence"].map(purposeKey=>({purposeKey,componentKind:"action" as const,componentRef:"submit"})),targetId:id,expectedTargetVersion:input.expectedVersion,commandId:key,bindingId:`count-submit-${key}`}):null;
  if(attachmentBinding)steps.push(...attachmentBinding.guards);
  if(action==="submit"||action==="approve"||action==="post"){
    if(!lines.length)throw new BusinessRuleError(409,"EMPTY_COUNT","Enter the counted products first.");
    steps.push(r.guardWarehouseActive(key,"warehouse",count.warehouse_id,actor.companyId));
    for(const [index,line] of lines.entries()){
      steps.push(stockGuard(key,index,count.warehouse_id,line),r.guardReviewProductVersion(key,`product-${index}`,line.product_id,line.product_version));
      const tracked=String(line.tracking_mode)!=="none",selected=lotLines.filter(l=>l.count_line_id===line.id);
      if(tracked&&(!selected.length||selected.reduce((sum,l)=>sum+Number(l.counted_quantity_milli),0)!==Number(line.counted_quantity_milli)))throw new BusinessRuleError(409,"COUNT_LOT_TOTAL_MISMATCH","Saved lot or serial evidence no longer matches the product count.");
      if(!tracked&&selected.length)throw new BusinessRuleError(409,"COUNT_LOT_INVALID","An untracked product contains unexpected lot evidence.");
      for(const [lotIndex,lot] of selected.entries())steps.push(
        lot.source_lot_id
          ? r.guardCountLotSnapshot(key,`count-lot-${index}-${lotIndex}`,lot.source_lot_id,count.warehouse_id,lot.snapshot_version,lot.snapshot_quantity_milli,lot.snapshot_value_minor)
          : r.guardNewLotIdentity(key,`count-lot-${index}-${lotIndex}`,lot.result_lot_id,actor.companyId,line.product_id,lot.lot_code,lot.serial_number)
      );
    }
  }
  if(action==="post"){
    const config=await r.variancePostingConfig(actor.companyId);if(!config)throw new BusinessRuleError(409,"VARIANCE_MAPPING_REQUIRED","Configure the stock count variance account (5400) in the operations ledger.");
    const periods=await r.postingPeriods(actor.companyId,count.count_date,count.count_date);if(periods.results.length!==1)throw new BusinessRuleError(409,"PERIOD_UNAVAILABLE","Exactly one open period must cover the count date.");
    if(qualityHold){
      const heldQuantity=Number(qualityHold.held_quantity_milli??0),dispositionQuantity=Number(qualityHold.disposition_quantity_milli??0),remainingQuantity=heldQuantity-dispositionQuantity;
      if(!Number.isSafeInteger(dispositionQuantity)||dispositionQuantity<=0||dispositionQuantity>heldQuantity)throw new BusinessRuleError(409,"QUALITY_DISPOSITION_INVALID","The controlled disposition quantity is no longer valid. Refresh the quality hold.");
      steps.push(r.guardQualityDisposition(key,"quality-disposition",qualityHold.id,actor.companyId,id,dispositionQuantity,heldQuantity));
      if(remainingQuantity>0){
        const remainingHoldId=`${qualityHold.id}-remaining-${id}`,remainingSourceId=qualityHold.source_id?`${qualityHold.source_id}:remaining:${id}`:null;
        remainingHoldSteps=[
          r.guardRemainingHoldUnique(key,"quality-remaining-hold",remainingHoldId),
          r.prepareRemainingHold(remainingHoldId,qualityHold.company_id,qualityHold.branch_id,qualityHold.warehouse_id,qualityHold.product_id,`Remaining quantity after partial quality scrap: ${String(qualityHold.reason)}`,qualityHold.due_date,qualityHold.created_by,now,now,qualityHold.lot_id,remainingQuantity,qualityHold.source_type,remainingSourceId,qualityHold.spec_id,qualityHold.spec_version,"partial"),
          r.prepareRemainingHoldNotice(`${remainingHoldId}-notice`,qualityHold.company_id,remainingHoldId,now,qualityHold.company_id,qualityHold.branch_id,now),
        ];
      }
      steps.push(r.prepareQualityDisposal(actor.userId,now,now,qualityHold.id));
    }
    let gains=0,losses=0;
    for(const [index,line] of lines.entries()){
      const qty=Number(line.counted_quantity_milli)-Number(line.snapshot_quantity_milli),value=Number(line.counted_value_minor)-Number(line.snapshot_value_minor);if(value>0)gains+=value;else losses-=value;
      steps.push(r.guardPostingMovementDate(key,`date-${index}`,count.warehouse_id,line.product_id,count.count_date));
      if(Number(line.snapshot_version)===0)steps.push(r.prepareStock(count.warehouse_id,line.product_id));
      steps.push(r.prepareCountedStock(line.counted_quantity_milli,line.counted_value_minor,count.warehouse_id,line.product_id));
      steps.push(r.prepareAdjustmentMove(`${id}-${index}`,id,count.warehouse_id,line.product_id,qty,value,count.count_date,now));
      for(const [lotIndex,lot] of lotLines.filter(l=>l.count_line_id===line.id).entries()){
        if(lot.source_lot_id)steps.push(r.prepareCountedLotBalance(lot.counted_quantity_milli,lot.counted_value_minor,lot.source_lot_id,count.warehouse_id),r.prepareCountedLotStatus(lot.counted_quantity_milli,lot.source_lot_id));
        else steps.push(r.prepareFoundLot(lot.result_lot_id,actor.companyId,line.product_id,lot.tracking_mode,lot.lot_code,lot.serial_number,lot.manufactured_date,lot.expiry_date,"active",actor.userId,now),r.prepareFoundLotBalance(lot.result_lot_id,count.warehouse_id,lot.counted_quantity_milli,lot.counted_value_minor));
        const lotQty=Number(lot.counted_quantity_milli)-Number(lot.snapshot_quantity_milli),lotValue=Number(lot.counted_value_minor)-Number(lot.snapshot_value_minor);
        if(lotQty||lotValue)steps.push(r.prepareAdjustmentLotMove(`${id}-${index}-${lotIndex}`,lot.result_lot_id,count.warehouse_id,"stock_count",String(lot.id),lotQty,lotValue,count.count_date,actor.userId,now));
      }
    }
    if(qualityHold?.lot_id)steps.push(r.prepareScrappedLot(qualityHold.lot_id,qualityHold.lot_id));
    if(remainingHoldSteps.length)steps.push(...remainingHoldSteps);
    if(!Number.isSafeInteger(gains+losses))throw new BusinessRuleError(422,"VALUE_OVERFLOW","Stock count exceeds supported precision.");
    steps.push(r.guardOpenPeriod(key,"open-period",periods.results[0].id));
    if(gains||losses){const journal=await ports.prepareJournal(actor,{chartId:String(config.chart_id),periodId:String(periods.results[0].id),entryDate:String(count.count_date),currency:String(config.currency),memo:`${count.number} · ${input.reason}`,sourceType:"stock_count",sourceId:id,isOpening:false,lines:[...(gains?[{accountId:String(config.inventory_account_id),debit:minorToDecimal(gains),credit:"0"},{accountId:String(config.variance_account_id),debit:"0",credit:minorToDecimal(gains)}]:[]),...(losses?[{accountId:String(config.variance_account_id),debit:minorToDecimal(losses),credit:"0"},{accountId:String(config.inventory_account_id),debit:"0",credit:minorToDecimal(losses)}]:[])]},key,"posted");journalId=journal.result.id;steps.push(...journal.steps);}
  }
  steps.push(r.prepareCountDecision(status,input.reason??null,action,actor.userId,action,now,action,now,journalId,now,id));
  if(qualityHold&&action==='reject')steps.push(
    r.prepareQualityRejection(now,qualityHold.id,id),
    r.prepareQualityRejectionEvent(`quality-disposition-${key}`,qualityHold.id,id,actor.userId,qualityHold.version,input.reason,now)
  );
  if(qualityHold&&action==='post')steps.push(
    r.prepareQualityPostEvent(`quality-disposition-${key}`,qualityHold.id,id,actor.userId,qualityHold.version,input.reason,now),
    r.prepareQualityRequesterNotice(`${key}-quality-requester`,actor.companyId,qualityHold.disposition_requested_by,'quality_hold',qualityHold.id,Number(qualityHold.version)+1,'Quality scrap posted with inventory and accounting evidence',now)
  );
  if(action!=="submit")steps.push(r.prepareDecisionHistory(ports.identifiers.next(),id,key,action,actor.userId,input.expectedVersion,input.reason,now));
  if(review)steps.push(r.prepareDecisionEvidence(ports.identifiers.next(),key,id,operation,actor.userId,actor.assignmentId,input.expectedVersion,await ports.hash(JSON.stringify({reason:input.reason,lines,lotLines})),now));
  if(attachmentBinding)steps.push(...attachmentBinding.steps);
  return ports.commands.commit(actor,key,operation,input,id,input.expectedVersion+1,{id,status,version:input.expectedVersion+1,journalId},steps);
}
return {listCounts,countsPage,getCount,countDetail,countOptions,saveCount,transitionCount};}

async function assertLegacyCountWriter(db:SqlDatabase,actor:WorkContext,id:string){
 const {write}=await holdingResources(actor.holdingId);if(!(write instanceof PostgresDatabase))throw new ApiError(503,'COUNT_TRANSACTION_REQUIRED','Stock counts require the owned Holding transaction.');write.assertActiveTransaction(db);
 if(await serviceCountPersistedMarker(db,id))throw new ApiError(404,'COUNT_NOT_FOUND','Stock count not found in this workspace.');
}
async function inward<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof ApiError)throw new BusinessRuleError(error.status,error.code,error.message);throw error;}}
async function exposed<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
async function countListScope(db:SqlDatabase,actor:WorkContext){
 const mode=await commercePackageEnforcementMode();await countSourceAccess(db,actor);
 let current=true;try{await requireQueuedCommandAuthority(db,actor,'inventory.read');}catch(error){if(error instanceof ApiError&&(error.status===401||error.status===403))current=false;else throw error;}
 const marked=`EXISTS(SELECT 1 FROM (${initialPhysicalStockMarkedRows} UNION ALL ${manufacturingInitialPhysicalStockMarkedRows} UNION ALL ${posInitialPhysicalStockMarkedRows} UNION ALL ${serviceInitialPhysicalStockMarkedRows}) initial_marker WHERE initial_marker.id=c.id)`;
 const predicate=await countSourcePurchasePredicate('c.id','c.company_id','history','count_list_clock.now_ms');
 return `EXISTS(WITH count_list_clock AS MATERIALIZED (SELECT ${packageClockSql} now_ms) SELECT 1 FROM count_list_clock WHERE CASE WHEN ${marked} THEN ${current?'TRUE':'FALSE'} AND ${predicate} ELSE ${mode==='enforced'?predicate:'TRUE'} END)`;
}
async function requireCountListHistory(db:SqlDatabase,actor:WorkContext){
 const access=await countSourceAccess(db,actor);if(!access||access.history)return;
 const where=await countListScope(db,actor);
 const included=await db.prepare(`SELECT 1 FROM inventory_counts c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND ${where} LIMIT 1`).bind(actor.companyId,actor.branchId,actor.branchId).first();
 if(!included)await requireCountPurchasedRead(db,actor);
}
export function inventoryCountApplication(db:SqlDatabase,context?:WorkContext,initial?:{input:unknown;proof:Record<string,unknown>;marker?:"_initialPhysicalStockCount"|"_manufacturingInitialPhysicalStockCount"|"_posInitialPhysicalStockCount"}){const repository:InventoryCountRepository<SqlStatement>={async counts(companyId:string,branchId:string | null,branchId2:string | null){const purchase=context?await countListScope(db,context):"TRUE";return db.prepare(`SELECT c.*,w.name warehouse_name,EXISTS(SELECT 1 FROM (${initialPhysicalStockCountSourceRows}) actual_initial WHERE actual_initial.id=c.id AND actual_initial.company_id=c.company_id) initial_physical_source,EXISTS(SELECT 1 FROM (${await manufacturingInitialPhysicalStockCountSourceRows()}) actual_mfg_initial WHERE actual_mfg_initial.id=c.id AND actual_mfg_initial.company_id=c.company_id) manufacturing_initial_physical_source,EXISTS(SELECT 1 FROM (${posInitialPhysicalStockCountSourceRows}) actual_pos_initial WHERE actual_pos_initial.id=c.id AND actual_pos_initial.company_id=c.company_id) pos_initial_physical_source,EXISTS(SELECT 1 FROM (${await serviceInitialPhysicalStockCountSourceRows()}) actual_service_initial WHERE actual_service_initial.id=c.id AND actual_service_initial.company_id=c.company_id) service_initial_physical_source FROM inventory_counts c ${inventorycommerceProjection.countWarehouse} WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND ${purchase} ORDER BY c.updated_at DESC LIMIT 250`).bind(companyId,branchId,branchId2).all<CountRow>();},
async readPage(actor:WorkContext,query:{q?:string;status?:string;cursor?:string}){const purchase=await countListScope(db,actor);return readListPage<CountRow & {id:string;page_key:string}>(db,{
    sql:`SELECT c.*,w.name warehouse_name,chart.base_currency currency,c.updated_at::text AS page_key,EXISTS(SELECT 1 FROM (${initialPhysicalStockCountSourceRows}) actual_initial WHERE actual_initial.id=c.id AND actual_initial.company_id=c.company_id) initial_physical_source,EXISTS(SELECT 1 FROM (${await manufacturingInitialPhysicalStockCountSourceRows()}) actual_mfg_initial WHERE actual_mfg_initial.id=c.id AND actual_mfg_initial.company_id=c.company_id) manufacturing_initial_physical_source,EXISTS(SELECT 1 FROM (${posInitialPhysicalStockCountSourceRows}) actual_pos_initial WHERE actual_pos_initial.id=c.id AND actual_pos_initial.company_id=c.company_id) pos_initial_physical_source,EXISTS(SELECT 1 FROM (${await serviceInitialPhysicalStockCountSourceRows()}) actual_service_initial WHERE actual_service_initial.id=c.id AND actual_service_initial.company_id=c.company_id) service_initial_physical_source FROM inventory_counts c
      ${inventorycommerceProjection.countWarehouse} ${inventorycommerceProjection.countSettings} ${inventoryfinanceProjection.countCurrency}
      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?='' OR c.status=?)
      AND (?='' OR strpos(lower(c.number||' '||w.name||' '||c.reason),lower(?))>0) AND ${purchase}`,
    args:[actor.companyId,actor.branchId,actor.branchId,query.status??'',query.status??'',query.q??'',query.q??''],
    cursor:query.cursor,descending:true,scope:[actor.companyId,actor.branchId,'counts',query.q??'',query.status??''],
  });},
async scopedCount(id:string,companyId:string,branchId:string | null,branchId2:string | null){return db.prepare(`SELECT c.*,w.name warehouse_name,chart.base_currency currency FROM inventory_counts c ${inventorycommerceProjection.countWarehouse} ${inventorycommerceProjection.countSettings} ${inventoryfinanceProjection.countCurrency} WHERE c.id=? AND c.company_id=? AND (?::text IS NULL OR c.branch_id=?)`).bind(id,companyId,branchId,branchId2).first<CountRow>();},
async countLines(warehouse_id:string | number | null,id:string){return db.prepare(`SELECT l.*,p.sku,p.tracking_mode,s.quantity_milli current_quantity_milli,s.value_minor current_value_minor,COALESCE(s.version,0) current_version FROM inventory_count_lines l ${inventorycommerceProjection.lineProduct} ${inventorycommerceProjection.lineStock} WHERE l.count_id=? ORDER BY l.ordinal`).bind(warehouse_id,id).all<CountRow>();},
async countLotLines(warehouse_id:string | number | null,id:string){return db.prepare("SELECT cl.*,b.quantity_milli current_quantity_milli,b.value_minor current_value_minor,COALESCE(b.version,0) current_version FROM inventory_count_lot_lines cl JOIN inventory_count_lines l ON l.id=cl.count_line_id LEFT JOIN inventory_lot_balances b ON b.lot_id=cl.result_lot_id AND b.warehouse_id=? WHERE l.count_id=? ORDER BY l.ordinal,cl.id").bind(warehouse_id,id).all<CountRow>();},
async countDecisions(companyId:string,id:string){return db.prepare(`SELECT d.*,COALESCE(p.legal_name,d.actor_id) actor_name FROM inventory_count_decisions d ${inventorypeople_payrollProjection.decisionActor} WHERE d.count_id=? ORDER BY d.created_at DESC`).bind(companyId,id).all<CountRow>();},
async lotOptions(companyId:string,branchId:string | null,branchId2:string | null){return db.prepare(`SELECT l.*,b.warehouse_id,b.quantity_milli,b.value_minor,b.version balance_version FROM inventory_lots l JOIN inventory_lot_balances b ON b.lot_id=l.id ${inventorycommerceProjection.lotWarehouse} WHERE l.company_id=? AND b.quantity_milli>0 AND (?::text IS NULL OR w.branch_id=?) ORDER BY l.expiry_date NULLS LAST,l.created_at,l.id`).bind(companyId,branchId,branchId2).all<CountRow>();},
guardCountVersion(key:string,value:"count-version",id:string | number | null,company_id:string | number | null,version:number,statuses:string[]){return assertion(db,key,value,`EXISTS(SELECT 1 FROM inventory_counts WHERE id=? AND company_id=? AND version=? AND status IN (${statuses.map(()=>"?").join(",")}))`,[id,company_id,version,...statuses]);},
async currentProductLots(companyId:string,productId:string,id:string | number | null){return db.prepare("SELECT l.*,b.quantity_milli,b.value_minor,b.version balance_version FROM inventory_lots l JOIN inventory_lot_balances b ON b.lot_id=l.id WHERE l.company_id=? AND l.product_id=? AND b.warehouse_id=? AND b.quantity_milli>0 ORDER BY l.id").bind(companyId,productId,id).all<CountRow>();},
guardMovementDate(key:string,value:string,id:string | number | null,productId:string,countDate:string){return assertion(db,key,value,"NOT EXISTS(SELECT 1 FROM inventory_ledger WHERE warehouse_id=? AND product_id=? AND movement_date>?)",[id,productId,countDate]);},
prepareCountRevision(countDate:string,reason:string,value:number,userId:string,now:number,record:string){return db.prepare("UPDATE inventory_counts SET count_date=?,reason=?,net_value_minor=?,status='draft',prepared_by=?,review_reason=NULL,version=version+1,updated_at=? WHERE id=?").bind(countDate,reason,value,userId,now,record);},
clearCountLots(record:string){return db.prepare("DELETE FROM inventory_count_lot_lines WHERE count_line_id IN (SELECT id FROM inventory_count_lines WHERE count_id=?)").bind(record);},
clearCountLines(record:string){return db.prepare("DELETE FROM inventory_count_lines WHERE count_id=?").bind(record);},
prepareCount(record:string,companyId:string,branch_id:string | number | null,id:string | number | null,value:string,countDate:string,reason:string,value2:number,userId:string,userId2:string,now:number,now2:number){return db.prepare("INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,net_value_minor,created_by,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)").bind(record,companyId,branch_id,id,value,countDate,reason,value2,userId,userId2,now,now2);},
prepareCountLine(id:string | number | null,record:string,product_id:string | number | null,product_version:string | number | null,description:string | number | null,unit:string | number | null,snapshot_quantity_milli:string | number | null,snapshot_value_minor:string | number | null,snapshot_version:string | number | null,counted_quantity_milli:string | number | null,counted_value_minor:string | number | null,unit_cost_minor:string | number | null,ordinal:string | number | null){return db.prepare("INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,unit_cost_minor,ordinal) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(id,record,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,unit_cost_minor,ordinal);},
prepareCountLotLine(id:string,countLineId:string,sourceLotId:string | null,resultLotId:string,trackingMode:"lot" | "serial",lotCode:string | null,serialNumber:string | null,manufacturedDate:string | null,expiryDate:string | null,snapshotQuantity:number,snapshotValue:number,snapshotVersion:number,countedQuantity:number,countedValue:number,unitCost:number | null){return db.prepare("INSERT INTO inventory_count_lot_lines(id,count_line_id,source_lot_id,result_lot_id,tracking_mode,lot_code,serial_number,manufactured_date,expiry_date,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,unit_cost_minor) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(id,countLineId,sourceLotId,resultLotId,trackingMode,lotCode,serialNumber,manufacturedDate,expiryDate,snapshotQuantity,snapshotValue,snapshotVersion,countedQuantity,countedValue,unitCost);},
async qualityHold(quality_hold_id:string | number,companyId:string){return db.prepare(`SELECT * ${qualitySources.inventory_counts_inventory_quality_holds_from} WHERE id=? AND company_id=?`).bind(quality_hold_id,companyId).first<CountRow>();},
guardCountLotSnapshot(key:string,value:string,source_lot_id:string | number,warehouse_id:string | number | null,snapshot_version:string | number | null,snapshot_quantity_milli:string | number | null,snapshot_value_minor:string | number | null){return assertion(db,key,value,"EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=? AND version=? AND quantity_milli=? AND value_minor=?)",[source_lot_id,warehouse_id,snapshot_version,snapshot_quantity_milli,snapshot_value_minor]);},
guardNewLotIdentity(key:string,value:string,result_lot_id:string | number | null,companyId:string,product_id:string | number | null,lot_code:string | number | null,serial_number:string | number | null){return assertion(db,key,value,"NOT EXISTS(SELECT 1 FROM inventory_lots WHERE id=? OR (company_id=? AND product_id=? AND ((tracking_mode='lot' AND lot_code=?) OR (tracking_mode='serial' AND serial_number=?))))",[result_lot_id,companyId,product_id,lot_code,serial_number]);},
guardQualityDisposition(key:string,value:"quality-disposition",id:string | number | null,companyId:string,id2:string,dispositionQuantity:number,heldQuantity:number){return assertion(db,key,value,`EXISTS(SELECT 1 ${qualitySources.inventory_counts_inventory_quality_holds_from} WHERE id=? AND company_id=? AND status='disposition_pending' AND disposition_count_id=? AND disposition_quantity_milli=? AND held_quantity_milli=? AND last_result='fail')`,[id,companyId,id2,dispositionQuantity,heldQuantity]);},
guardRemainingHoldUnique(key:string,value:"quality-remaining-hold",remainingHoldId:string){return assertion(db,key,value,`NOT EXISTS(SELECT 1 ${qualitySources.inventory_counts_inventory_quality_holds_from} WHERE id=?)`,[remainingHoldId]);},
...inventoryCountEffects(db),

guardPostingMovementDate(key:string,value:string,warehouse_id:string | number | null,product_id:string | number | null,count_date:string | number | null){return assertion(db,key,value,"NOT EXISTS(SELECT 1 FROM inventory_ledger WHERE warehouse_id=? AND product_id=? AND movement_date>?)",[warehouse_id,product_id,count_date]);},
prepareAdjustmentMove(value:string,id:string,warehouse_id:string | number | null,product_id:string | number | null,qty:number,value2:number,count_date:string | number | null,now:number){return db.prepare("INSERT INTO inventory_adjustment_moves(id,count_id,warehouse_id,product_id,quantity_milli,value_minor,movement_date,created_at) VALUES(?,?,?,?,?,?,?,?)").bind(value,id,warehouse_id,product_id,qty,value2,count_date,now);},
prepareCountedLotBalance(counted_quantity_milli:string | number | null,counted_value_minor:string | number | null,source_lot_id:string | number,warehouse_id:string | number | null){return db.prepare("UPDATE inventory_lot_balances SET quantity_milli=?,value_minor=?,version=version+1 WHERE lot_id=? AND warehouse_id=?").bind(counted_quantity_milli,counted_value_minor,source_lot_id,warehouse_id);},
prepareCountedLotStatus(counted_quantity_milli:string | number | null,source_lot_id:string | number){return db.prepare("UPDATE inventory_lots SET status=CASE WHEN ?=0 THEN 'depleted' ELSE 'active' END WHERE id=?").bind(counted_quantity_milli,source_lot_id);},
prepareFoundLot(result_lot_id:string | number | null,companyId:string,product_id:string | number | null,tracking_mode:string | number | null,lot_code:string | number | null,serial_number:string | number | null,manufactured_date:string | number | null,expiry_date:string | number | null,value:"active",userId:string,now:number){return db.prepare("INSERT INTO inventory_lots(id,company_id,product_id,tracking_mode,lot_code,serial_number,manufactured_date,expiry_date,status,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)").bind(result_lot_id,companyId,product_id,tracking_mode,lot_code,serial_number,manufactured_date,expiry_date,value,userId,now);},
prepareFoundLotBalance(result_lot_id:string | number | null,warehouse_id:string | number | null,counted_quantity_milli:string | number | null,counted_value_minor:string | number | null){return db.prepare("INSERT INTO inventory_lot_balances(lot_id,warehouse_id,quantity_milli,value_minor) VALUES(?,?,?,?)").bind(result_lot_id,warehouse_id,counted_quantity_milli,counted_value_minor);},
prepareAdjustmentLotMove(value:string,result_lot_id:string | number | null,warehouse_id:string | number | null,value2:"stock_count",value3:string,lotQty:number,lotValue:number,count_date:string | number | null,userId:string,now:number){return db.prepare("INSERT INTO inventory_lot_moves(id,lot_id,warehouse_id,source_type,source_id,quantity_milli,value_minor,movement_date,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?)").bind(value,result_lot_id,warehouse_id,value2,value3,lotQty,lotValue,count_date,userId,now);},
prepareScrappedLot(lot_id:string | number,lot_id2:string | number){return db.prepare("UPDATE inventory_lots SET status='scrapped' WHERE id=? AND NOT EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND quantity_milli>0)").bind(lot_id,lot_id2);},
prepareCountDecision(status:"submitted" | "posted" | "approved" | "rejected" | "cancelled",value:string | null,action:"submit" | "reject" | "cancel" | "approve" | "post",userId:string,action2:"submit" | "reject" | "cancel" | "approve" | "post",now:number,action3:"submit" | "reject" | "cancel" | "approve" | "post",now2:number,journalId:string | null,now3:number,id:string){return db.prepare("UPDATE inventory_counts SET status=?,review_reason=?,approved_by=CASE WHEN ?='approve' THEN ? ELSE approved_by END,submitted_at=CASE WHEN ?='submit' THEN ? ELSE submitted_at END,posted_at=CASE WHEN ?='post' THEN ? ELSE posted_at END,journal_id=COALESCE(?,journal_id),version=version+1,updated_at=? WHERE id=?").bind(status,value,action,userId,action2,now,action3,now2,journalId,now3,id);},

prepareDecisionHistory(value:string,id:string,key:string,action:"reject" | "cancel" | "approve" | "post",userId:string,expectedVersion:number,reason:string | undefined,now:number){return db.prepare("INSERT INTO inventory_count_decisions(id,count_id,command_id,action,actor_id,reviewed_version,reason,created_at) VALUES(?,?,?,?,?,?,?,?)").bind(value,id,key,action,userId,expectedVersion,reason,now);},...owner0(db),...owner1(db),...owner2(db),...owner3(db)};return createInventoryCountApplication({repository,clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},hash:sha256,requirePermission:(...args)=>{try{return requirePermission(...args);}catch(error){if(error instanceof ApiError)throw new BusinessRuleError(error.status,error.code,error.message);throw error;}},commands:{replay:async<Result>(actor:WorkContext,key:string,operation:string,id:string,input:unknown)=>{await inward(()=>assertLegacyCountWriter(db,actor,id));const value=await inward(()=>replayCommand<Result&Record<string,unknown>>(db,actor,key,operation,id,initial&&operation==='inventory.count.create'?initial.input:input));if(value&&initial){const {[initial.marker??"_initialPhysicalStockCount"]:privateSource,...publicResult}=value;void privateSource;return publicResult as Result;}return value;},commit:async<Result>(actor:WorkContext,key:string,operation:string,input:unknown,id:string,version:number,result:Result,effects:SqlStatement[])=>{await inward(()=>assertLegacyCountWriter(db,actor,id));try{if(initial&&operation==='inventory.count.create'){await inward(()=>nativeWorkflowCommit(db,actor,key,operation,initial.input,id,version,{...result,[initial.marker??"_initialPhysicalStockCount"]:initial.proof},effects));return result;}return await inward(()=>nativeWorkflowCommit(db,actor,key,operation,input,id,version,result,effects));}catch(error){const code=(error as {code?:unknown})?.code;if(code==='23514'||/constraint|UNIQUE/i.test(String(error))){const conflict=new BusinessRuleError(409,'CONFLICT','The record changed, a reference is unavailable, or this value already exists. Refresh and review again.');conflict.cause=error;throw conflict;}throw error;}}},prepareJournal:(...args)=>inward(()=>prepareJournal(db,...args)),prepareEvidence:(...args)=>inward(()=>prepareBusinessEvidence(db,...args))});}
export async function listCounts(actor:WorkContext){const {write}=await holdingResources(actor.holdingId);await requireCountListHistory(write,actor);return exposed(()=>inventoryCountApplication(write,actor).listCounts(actor));}
export async function countsPage(actor:WorkContext,query:{q?:string;status?:string;cursor?:string}){const {write}=await holdingResources(actor.holdingId);await requireCountListHistory(write,actor);return exposed(()=>inventoryCountApplication(write,actor).countsPage(actor,query));}
export async function getCount(actor:WorkContext,id:string,provided?:SqlDatabase){const write=provided??(await holdingResources(actor.holdingId)).write;await requireCountPurchasedRead(write,actor,id);return exposed(()=>inventoryCountApplication(write).getCount(actor,id));}
export async function countDetail(actor:WorkContext,id:string){const {write}=await holdingResources(actor.holdingId);await requireCountPurchasedRead(write,actor,id);return exposed(()=>inventoryCountApplication(write).countDetail(actor,id));}
export async function countOptions(actor:WorkContext){const {write}=await holdingResources(actor.holdingId);await requireCountPurchasedRead(write,actor);return exposed(()=>inventoryCountApplication(write).countOptions(actor));}
export async function saveCount(actor:WorkContext,id:string|null,input:z.infer<typeof countSchema>,key:string){const {write}=await holdingResources(actor.holdingId);return withCountPurchasedCommand(write,actor,{key,operation:id?"inventory.count.update":"inventory.count.create",id:id??`count-${key}`,purpose:"new-work",permission:"inventory.prepare",existing:!!id},tx=>exposed(()=>inventoryCountApplication(tx).saveCount(actor,id,input,key)));}
export async function transitionCount(actor:WorkContext,id:string,action:"submit"|"reject"|"cancel"|"approve"|"post",input:z.infer<typeof countActionSchema>,key:string){const {write}=await holdingResources(actor.holdingId);return withCountPurchasedCommand(write,actor,{key,operation:`inventory.count.${action}`,id,purpose:action==="submit"?"new-work":"settle-existing",permission:["post","approve","reject"].includes(action)?"inventory.approve":"inventory.prepare",financial:action==="post",existing:true},tx=>exposed(()=>inventoryCountApplication(tx).transitionCount(actor,id,action,input,key)));}
