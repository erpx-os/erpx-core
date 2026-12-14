import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertAssetPackageObligationSources} from "@erpx/assets-server/public/package-obligations";
import {maintenanceSettlementInventoryReadLocks} from "@erpx/inventory-server/public/maintenance-settlement-sources";
import {executeNativeAll,executeNativeRun} from "@erpx/platform-runtime-server/public/native-plan";
import {maintenancePlan} from "./finance-record-sources";
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockMaintenancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await executeNativeRun(database,await maintenancePlan("maintenance_lk_package_sources",[],'lock',{companyId}));await database.batch(maintenanceSettlementInventoryReadLocks(database));sources.set(database,companyId);}
export function assertMaintenancePackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error("MAINTENANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertAssetPackageObligationSources(owner,database,companyId);}
export async function maintenancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertMaintenancePackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="maintenance"||!["assets","assets-preventive","assets-parts-costs"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("MAINTENANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await executeNativeAll<{kind:string;id:string;version:number;state:string;pending:boolean}>(database,await maintenancePlan("maintenance_rd_package_facts",[input.companyId,input.packageId],'read',{companyId:input.companyId}))).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"maintenance",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
