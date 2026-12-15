import 'server-only';
import {nativeInventoryLock,nativeInventoryReadFirst} from './native-inventory-read';
import {serviceInitialCountExists,nativeServiceCountPersistedMarker} from './native-service-count-source';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {checkPurchasedCapability} from '@erpx/commercial-server/public/purchase-boundary-client';
import {serviceInitialPhysicalStockCommerceLocks} from '@erpx/commerce-server/public/service-initial-physical-stock-sources';
import {initialPhysicalStockCountFinanceLeases} from '@erpx/finance-server/public/initial-physical-stock-count-sources';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {holdingResources} from '@erpx/platform-runtime-server/public/runtime';
import {serviceInitialPhysicalStockCapabilities,serviceInitialPhysicalStockMarker} from '@erpx/inventory-server/adapters/service-initial-physical-stock-count-source-sql';
export {serviceInitialPhysicalStockCapabilities} from '@erpx/inventory-server/adapters/service-initial-physical-stock-count-source-sql';
/** Routing hint only: current authorization and full source evidence are rechecked by Rust. */
export async function serviceCountWriterOwner(actor:WorkContext,id:string):Promise<'service'|'other'>{
 const database=(await holdingResources(actor.holdingId)).write;
 return serviceCountWriterOwnerInDatabase(database,actor,id);
}
async function serviceCountWriterOwnerInDatabase(database:SqlDatabase,actor:WorkContext,id:string):Promise<'service'|'other'>{
 const marked=await serviceCountPersistedMarker(database,id);
 if(!marked)return 'other';
 const native=await serviceInitialCountExists(database,id,actor.companyId);
 if(!native||!await serviceInitialPhysicalStockCountSource(database,actor,id))throw new ApiError(404,'COUNT_NOT_FOUND','Stock count not found in this workspace.');
 return 'service';
}
/** Marker detection deliberately ignores Company so corrupt and foreign markers
 * cannot be mistaken for ordinary legacy-owned counts. */
export async function serviceCountPersistedMarker(database:SqlDatabase,id:string):Promise<boolean>{
 return nativeServiceCountPersistedMarker(database,id);
}
export async function serviceInitialPhysicalStockCountMarked(database:SqlDatabase,id:string){return !!(await nativeInventoryReadFirst('inventory_rd_count_marked_exists',[serviceInitialPhysicalStockMarker,id],database));}
export async function serviceInitialPhysicalStockCountSource(database:SqlDatabase,scope:{companyId:string;branchId:string|null},id:string){const row=await nativeInventoryReadFirst<{proof:string}>('inventory_rd_service_count_source_proof',[id,scope.companyId,scope.branchId,scope.branchId],database);return row?.proof??null;}
export async function serviceInitialPhysicalStockSourceLeases(database:SqlDatabase){const receipts=await nativeInventoryLock('inventory_lock_count_source_receipts',[],database),inventory=await nativeInventoryLock('inventory_lock_count_source_inventory_ledger',[],database);return [...receipts,...inventory,...serviceInitialPhysicalStockCommerceLocks(database),...initialPhysicalStockCountFinanceLeases(database)];}
async function requireServiceInitialPhysicalStockAuthority(database:SqlDatabase,actor:WorkContext,permission='inventory.read'){
 if(actor.departmentId)throw new ApiError(403,'INVENTORY_SCOPE_REQUIRED','Use a current Company or Branch Stock assignment.');
 requirePermission(actor,'inventory.read');requirePermission(actor,permission);
 const current=await requireQueuedCommandAuthority(database,actor,permission);requirePermission(current,'inventory.read');
 for(const moduleId of ['field_service','inventory','finance'] as const)await assertProductionModuleEnabled(database,actor.companyId,moduleId);
 return current;
}
export async function requireServiceInitialPhysicalStockHistory(database:SqlDatabase,actor:WorkContext,id:string){
 await requireServiceInitialPhysicalStockAuthority(database,actor);
 const source=await serviceInitialPhysicalStockCountSource(database,actor,id);if(!source)throw new ApiError(404,'COUNT_NOT_FOUND','The original Initial Physical Stock Count is unavailable.');
 for(const capability of serviceInitialPhysicalStockCapabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:'history'});return source;
}
