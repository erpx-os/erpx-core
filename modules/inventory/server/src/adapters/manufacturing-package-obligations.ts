import {recordAttachmentVersionSourceReadLocks} from '@erpx/files-server/public/record-version-receipts';
import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertManufacturingPackageObligationSources} from "@erpx/manufacturing-server/public/package-obligations";
import {nativeInventoryLock,nativeInventoryReadAll} from './native-inventory-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockManufacturingInventoryPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(recordAttachmentVersionSourceReadLocks(database));await database.batch(await nativeInventoryLock('inventory_lock_manufacturing_package_obligations',[],database));sources.set(database,companyId);}
export async function manufacturingInventoryPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("MANUFACTURING_INVENTORY_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertManufacturingPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="inventory"||!["manufacturing","manufacturing-mrp"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("MANUFACTURING_INVENTORY_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeInventoryReadAll<{kind:string;id:string;fact:string;pending:boolean}>('inventory_rd_manufacturing_package_obligations',[input.companyId,input.packageId==="manufacturing"],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"inventory",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending!==false).length};
}
