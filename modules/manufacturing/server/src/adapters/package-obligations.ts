import "server-only";
import {manufacturingPurchaseSourceReadLocks} from "@erpx/manufacturing-server/adapters/purchases";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {nativeManufacturingLock,nativeManufacturingReadAll,planLockEffects} from "./native-manufacturing-read";
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockManufacturingPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await planLockEffects(manufacturingPurchaseSourceReadLocks(database)));await database.batch(await nativeManufacturingLock("manufacturing_lock_package_obligations",[],database));sources.set(database,companyId);}
export function assertManufacturingPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error("MANUFACTURING_PACKAGE_OBLIGATION_SOURCE_REQUIRED");}
export async function manufacturingPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertManufacturingPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="manufacturing"||!["manufacturing","manufacturing-mrp"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("MANUFACTURING_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeManufacturingReadAll<Record<string,string>>("package-obligations-facts",{companyId:input.companyId,full:input.packageId==="manufacturing"},database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"manufacturing",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.length};
}
