import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertManufacturingPackageObligationSources} from "@erpx/manufacturing-server/public/package-obligations";
import {nativeQualityPlanAll,nativeQualityLock} from "./native-quality-read";
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockManufacturingQualityPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await nativeQualityLock("quality_lock_manufacturing_obligations",database));sources.set(database,companyId);}
export async function manufacturingQualityPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("MANUFACTURING_QUALITY_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertManufacturingPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="quality"||!["manufacturing","manufacturing-mrp"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("MANUFACTURING_QUALITY_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 // Physical overlap is deliberately conservative withdrawal evidence, never a
 // purchase grant or authority to inspect another owner's Quality record.
 const facts=(await nativeQualityPlanAll("quality_rd_manufacturing_obligations",[input.companyId,input.packageId==="manufacturing"],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"quality",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.length};
}
