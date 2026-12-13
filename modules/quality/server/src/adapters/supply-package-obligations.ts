import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertSupplyInventoryPackageObligationSources} from "@erpx/inventory-server/public/supply-package-obligations";
import {qualityPurchaseSourceReadLocks} from "@erpx/quality-server/adapters/purchase-sources";
import {nativeQualityLock,nativeQualityPlanAll} from "./native-quality-read";

type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockSupplyQualityPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);
 await database.batch(await qualityPurchaseSourceReadLocks(database));
 await database.batch(await nativeQualityLock("quality_lock_supply_obligations",database));
 sources.set(database,companyId);
}
/** Actual basic receiving and advanced Supply Quality retain their unfinished
 * duties. Proven Sales-return quarantine keeps its Sales settlement owner. */
export async function supplyQualityPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);
 if(sources.get(database)!==input.companyId)throw Error("SUPPLY_QUALITY_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
 assertSupplyInventoryPackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="quality"||!["supply","supply-quality"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("SUPPLY_QUALITY_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeQualityPlanAll<{kind:string;id:string;fact:unknown;pending:boolean}>("quality_rd_supply_package_obligations",[input.companyId,input.packageId==="supply"],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"quality",observedAt:input.now,
 revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending!==false).length};
}
