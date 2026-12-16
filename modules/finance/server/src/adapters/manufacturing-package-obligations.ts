import "server-only";
import {nativeFinanceLock} from './native-finance-lock';
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertManufacturingPackageObligationSources} from "@erpx/manufacturing-server/public/package-obligations";
import {nativeFinanceReadAll} from './native-finance-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockManufacturingFinancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await nativeFinanceLock('finance_lock_journals_calculation_share', [], database));sources.set(database,companyId);}
export async function manufacturingFinancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("MANUFACTURING_FINANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertManufacturingPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="finance"||!["manufacturing","manufacturing-mrp"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("MANUFACTURING_FINANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 // Count exact production phase identity and its reviewed secondary projection.
 // Finished output inventory and unrelated pooled/manual WIP are not clearing.
 const facts=(await nativeFinanceReadAll('finance_rd_manufacturing_package_obligations',[input.companyId,input.packageId==="manufacturing"],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"finance",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.length};
}
