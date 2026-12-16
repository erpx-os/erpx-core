import "server-only";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {nativeCommercialCapabilityPredicate} from "@erpx/commercial-server/public/purchased-capability-sql";
import {clockScopedPurchaseExistsSql,nativeRecordExistsSql,transferDetailHeadSql} from './read-tail-sql';
import contract from "./read-tail-sql.json" with { type: "json" };
const seg = contract as { readonly transferRecordSources: readonly string[] };

/** Filter actual warehouse-transfer identities before the consumer limit. Other
 * Inventory records, shared Stock facts and durable deliveries retain owners. */
export async function transferSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"staff"|"inbox"|"records"){
 const mode=await commercePackageEnforcementMode();
 if(mode!=="enforced"){
  if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"supply.transfers"});
  return {where:"TRUE",args:[] as unknown[]};
 }
 const id=surface==="staff"?"staff_notifications.record_id":surface==="inbox"?"e.source_id":"workspace_records.id";
 const company=surface==="staff"?"staff_notifications.company_id":surface==="inbox"?"e.company_id":"workspace_records.company_id";
 const relevant=surface==="records"?`(module_id='inventory' AND (${nativeRecordExistsSql('inventory_transfers','native_transfer',id)} OR ${nativeRecordExistsSql('inventory_transit','native_transit',id)}))`:`${surface==="staff"?"staff_notifications.record_type":"e.source_type"} IN ('transfer','stock_transfer','inventory_transfer','inventory_transit')`;
 if(actor.departmentId||!hasPermission(actor,"inventory.read"))return {where:`NOT (${relevant})`,args:[]};
 const parent=`FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit'`;
 const sources=`${seg.transferRecordSources[0]}${transferDetailHeadSql}${seg.transferRecordSources[1]}${parent}${seg.transferRecordSources[2]}${parent}${seg.transferRecordSources[3]}`;
 const visible=await clockScopedPurchaseExistsSql('transfer_source',sources,id,company,'inventory.read',await nativeCommercialCapabilityPredicate("transfer_source.company_id","supply.transfers","history","transfer_source_clock.now_ms"));
 return {where:`(NOT (${relevant}) OR ${visible})`,args:[actor.branchId,actor.branchId,actor.assignmentId,actor.userId,actor.role]};
}

