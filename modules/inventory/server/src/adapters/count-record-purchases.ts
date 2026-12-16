import {serviceInitialPhysicalStockCapabilities,serviceInitialPhysicalStockCountSourceRows,serviceInitialPhysicalStockMarkedRows} from '@erpx/inventory-server/adapters/service-initial-physical-stock-count-source-sql';
import {posInitialPhysicalStockCapabilities,posInitialPhysicalStockCountSourceRows,posInitialPhysicalStockMarkedRows} from '@erpx/inventory-server/adapters/pos-initial-physical-stock-count-source-sql';
import {manufacturingInitialPhysicalStockCountLanding} from '@erpx/inventory-server/domain/manufacturing-initial-physical-stock-entry';
import {manufacturingInitialPhysicalStockCapabilities,manufacturingInitialPhysicalStockCountSourceRows,manufacturingInitialPhysicalStockMarkedRows} from '@erpx/inventory-server/adapters/manufacturing-initial-physical-stock-count-source-sql';
import "server-only";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {nativeCommercialCapabilityPredicate} from "@erpx/commercial-server/public/purchased-capability-sql";
import {initialPhysicalStockCountSourceRows,initialPhysicalStockMarkedRows} from '@erpx/inventory-server/adapters/initial-physical-stock-count-source-sql';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {qualityDisposalCountRows} from "@erpx/inventory-server/adapters/quality-count-purchases";
import {allInitialPhysicalStockMarkedRowsSql,clockCteSql,countInitialMarkedExistsSql,sourceRowsExistsSql,nativeRecordExistsSql,branchScopeTupleSql,countAuthorityScopeSql} from './read-tail-sql';
import {nativeInventoryReadAll} from './native-inventory-read';
import contract from "./read-tail-sql.json" with { type: "json" };
const seg = contract as { readonly countRecordOrdinary: readonly string[]; readonly countRecordVisibleWith: readonly string[] };

/** Filter actual physical-count identities before the consumer limit. Other
 * Inventory records, shared Stock facts and durable deliveries retain owners. */
async function countSourcePurchaseBranches(id:string,company:string,purpose:"history"|"settle-existing",clock:string){
 const disposal=await qualityDisposalCountRows();
 const marked=countInitialMarkedExistsSql(initialPhysicalStockMarkedRows,id),manufacturingMarked=countInitialMarkedExistsSql(manufacturingInitialPhysicalStockMarkedRows,id,'marker');
 const initial=sourceRowsExistsSql(initialPhysicalStockCountSourceRows,'initial_source',id,company,`${(await Promise.all(['sales.orders','inventory.stock-core','finance.sales-posting'].map(async capability=>await nativeCommercialCapabilityPredicate('initial_source.company_id',capability,purpose,clock)))).join(' AND ')} AND ${['sales','inventory','finance'].map(module=>scheduledFeaturePredicate('initial_source.company_id',module)).join(' AND ')}`);
 const ordinary=`(${await nativeCommercialCapabilityPredicate(company,"supply.counts",purpose,clock)}${seg.countRecordOrdinary[0]}${disposal}${seg.countRecordOrdinary[1]}${id}${seg.countRecordOrdinary[2]}${company}${seg.countRecordOrdinary[3]}${await nativeCommercialCapabilityPredicate("actual_disposal.company_id","sales.orders",purpose,clock)}${seg.countRecordOrdinary[4]}${await nativeCommercialCapabilityPredicate("actual_disposal.company_id","inventory.stock-core",purpose,clock)}${seg.countRecordOrdinary[5]})`;
 const manufacturing=sourceRowsExistsSql(await manufacturingInitialPhysicalStockCountSourceRows(),'manufacturing_source',id,company,`${(await Promise.all(manufacturingInitialPhysicalStockCapabilities.map(async capability=>await nativeCommercialCapabilityPredicate('manufacturing_source.company_id',capability,purpose,clock)))).join(' AND ')} AND ${['manufacturing','inventory','finance'].map(module=>scheduledFeaturePredicate('manufacturing_source.company_id',module)).join(' AND ')}`);
 const serviceMarked=countInitialMarkedExistsSql(serviceInitialPhysicalStockMarkedRows,id,'marker'),service=sourceRowsExistsSql(await serviceInitialPhysicalStockCountSourceRows(),'pos_source',id,company,`${(await Promise.all(serviceInitialPhysicalStockCapabilities.map(async cap=>await nativeCommercialCapabilityPredicate('pos_source.company_id',cap,purpose,clock)))).join(' AND ')} AND ${['field_service','inventory','finance'].map(module=>scheduledFeaturePredicate('pos_source.company_id',module)).join(' AND ')}`);
 const posMarked=countInitialMarkedExistsSql(posInitialPhysicalStockMarkedRows,id,'marker'),pos=sourceRowsExistsSql(posInitialPhysicalStockCountSourceRows,'pos_source',id,company,`${(await Promise.all(posInitialPhysicalStockCapabilities.map(async cap=>await nativeCommercialCapabilityPredicate('pos_source.company_id',cap,purpose,clock)))).join(' AND ')} AND ${['pos','inventory','finance'].map(module=>scheduledFeaturePredicate('pos_source.company_id',module)).join(' AND ')}`);
 return [
  {key:'service',marked:serviceMarked,predicate:service},
  {key:'pos',marked:posMarked,predicate:pos},
  {key:'manufacturing',marked:manufacturingMarked,predicate:manufacturing},
  {key:'initial',marked,predicate:initial},
  {key:'ordinary',marked:null,predicate:ordinary},
 ] as const;
}
export async function countSourcePurchasePredicate(id:string,company:string,purpose:"history"|"settle-existing",clock:string){
 const branches=await countSourcePurchaseBranches(id,company,purpose,clock);
 return `(CASE WHEN ${branches[0].marked} THEN ${branches[0].predicate} WHEN ${branches[1].marked} THEN ${branches[1].predicate} WHEN ${branches[2].marked} THEN ${branches[2].predicate} WHEN ${branches[3].marked} THEN ${branches[3].predicate} ELSE ${branches[4].predicate} END)`;
}
export async function countSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"staff"|"inbox"|"records"){
 const mode=await commercePackageEnforcementMode();
 if(mode==='shadow')await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'supply.counts'});
 const id=surface==="staff"?"staff_notifications.record_id":surface==="inbox"?"e.source_id":"workspace_records.id";
 const company=surface==="staff"?"staff_notifications.company_id":surface==="inbox"?"e.company_id":"workspace_records.company_id";
 const relevant=surface==="records"?`(module_id='inventory' AND ${nativeRecordExistsSql('inventory_counts','native_count',id)})`:`${surface==="staff"?"staff_notifications.record_type":"e.source_type"} IN ('stock_count','inventory_stock_count')`;
 const initialMarked=`EXISTS(${allInitialPhysicalStockMarkedRowsSql(initialPhysicalStockMarkedRows,manufacturingInitialPhysicalStockMarkedRows,posInitialPhysicalStockMarkedRows,serviceInitialPhysicalStockMarkedRows)} initial_marker WHERE initial_marker.id=${id})`;
 const visibleArgs=[actor.branchId,actor.branchId,actor.assignmentId,actor.userId,actor.role];
 if(actor.departmentId||!hasPermission(actor,'inventory.read'))return {where:mode==='enforced'?`NOT (${relevant})`:`(NOT (${relevant}) OR NOT (${initialMarked}))`,args:[],alternatives:mode==='enforced'?[{where:`NOT (${relevant})`,args:[] as unknown[]}]:[{where:`NOT (${relevant})`,args:[] as unknown[]},{where:`(${relevant} AND NOT (${initialMarked}))`,args:[] as unknown[]}]};
 const predicate=await countSourcePurchasePredicate('count_source.id','count_source.company_id','history','count_source_clock.now_ms');
 const allowed=mode==='enforced'?predicate:`(NOT EXISTS(${allInitialPhysicalStockMarkedRowsSql(initialPhysicalStockMarkedRows,manufacturingInitialPhysicalStockMarkedRows,posInitialPhysicalStockMarkedRows,serviceInitialPhysicalStockMarkedRows)} marker WHERE marker.id=count_source.id) OR ${predicate})`;
 // Per-kind alternatives for body-bounded plan requests: pass-through,
 // unmarked, and one disjoint CASE branch each (negated higher-priority
 // markers), unioning exactly to the unsplit where. Binds are exact: only
 // the visible authority head carries placeholders.
 const visibleWith=async(branchPredicate:string)=>`${seg.countRecordVisibleWith[0]}${clockCteSql('count_source_clock')}${seg.countRecordVisibleWith[1]}${countAuthorityScopeSql('count_source')}${seg.countRecordVisibleWith[2]}${id}${seg.countRecordVisibleWith[3]}${company}${seg.countRecordVisibleWith[4]}${branchScopeTupleSql('count_source')}${seg.countRecordVisibleWith[5]}${await assignmentReadSql("count_source","inventory.read")}${seg.countRecordVisibleWith[6]}${branchPredicate}${seg.countRecordVisibleWith[7]}`;
 const visible=await visibleWith(allowed);
 const branches=await countSourcePurchaseBranches('count_source.id','count_source.company_id','history','count_source_clock.now_ms');
 const guardBranches=await countSourcePurchaseBranches(id,company,'history','count_source_clock.now_ms');
 const guardFor=(index:number)=>[...guardBranches.slice(0,index).map(branch=>`NOT (${branch.marked})`),...(guardBranches[index].marked?[`(${guardBranches[index].marked})`]:[])].join(' AND ');
 const branchAlternatives=await Promise.all(branches.map(async(branch,index)=>({where:`(${relevant} AND ${guardFor(index)} AND ${await visibleWith(branch.predicate)})`,args:visibleArgs})));
 const alternatives=mode==='enforced'
  ? [{where:`NOT (${relevant})`,args:[] as unknown[]},...branchAlternatives]
  : [{where:`NOT (${relevant})`,args:[] as unknown[]},{where:`(${relevant} AND NOT (${initialMarked}))`,args:[] as unknown[]},...(await Promise.all(branches.map(async(branch,index)=>({where:`(${relevant} AND ${initialMarked} AND ${guardFor(index)} AND ${await visibleWith(branch.predicate)})`,args:visibleArgs}))))];
 return {where:mode==='enforced'?`(NOT (${relevant}) OR ${visible})`:`(NOT (${relevant}) OR NOT (${initialMarked}) OR ${visible})`,args:visibleArgs,alternatives};
}
/** Resolve only native validated owner destinations after the shared reader's
 * before-limit visibility filter; callers never supply an arbitrary href. */
export async function initialPhysicalStockCountDestinations(database:SqlDatabase,actor:WorkContext,ids:readonly string[]){
 const selected=[...new Set(ids)].slice(0,500);if(!selected.length)return {} as Record<string,string>;
 if(actor.departmentId||!hasPermission(actor,'inventory.read'))return {};
 try{await requireQueuedCommandAuthority(database,actor,'inventory.read');}catch(error){if(error instanceof ApiError&&(error.status===401||error.status===403))return {};throw error;}
 const rows=await nativeInventoryReadAll<{id:string;kind:'sales'|'manufacturing'|'pos'|'service'}>('inventory_rd_count_initial_destinations',[actor.companyId,JSON.stringify(selected),actor.branchId,actor.branchId],database);
 return Object.fromEntries(rows.results.map(row=>[row.id,row.kind==='service'?`/services/field-service/settings/initial-stock/${encodeURIComponent(row.id)}`:row.kind==='pos'?`/pos/settings/initial-stock/${encodeURIComponent(row.id)}`:row.kind==='manufacturing'?`/${manufacturingInitialPhysicalStockCountLanding}/${encodeURIComponent(row.id)}`:`/customers-sales/sales/settings/initial-stock/${encodeURIComponent(row.id)}`]));
}
