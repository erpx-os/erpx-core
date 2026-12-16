import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {talentSettlementPlacementReadLocks as placementLocks} from "@erpx/organization-server/public/talent-settlement-sources";
import {assetsSettlementFinancialAssetReadLocks} from "@erpx/finance-server/public/assets-settlement-sources";
import {maintenanceAssetSettlementRefReadLocks} from "@erpx/maintenance-server/adapters/asset-settlement-refs";
import {maintenanceSettlementInventoryReadLocks} from "@erpx/inventory-server/public/maintenance-settlement-sources";
import {executeWithNativeEffects} from "@erpx/workflow-server/public/native-workflow-evidence";
import {nativeAssetsLock,nativeAssetsReadAll} from "./native-assets-read";
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockAssetPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await executeWithNativeEffects(database,[await nativeAssetsLock("asset-lock-package-obligation",{},database),...placementLocks(database),...assetsSettlementFinancialAssetReadLocks(database),...maintenanceAssetSettlementRefReadLocks(database),...maintenanceSettlementInventoryReadLocks(database)],{db:database,companyId});sources.set(database,companyId);}
export function assertAssetPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error("ASSETS_PACKAGE_OBLIGATION_SOURCE_REQUIRED");}
/** Retired TS obligation fallback; the registered owner read plans are byte-identical. */
export async function assetPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertAssetPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="assets"||!["assets","assets-preventive","assets-parts-costs"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("ASSETS_PACKAGE_OBLIGATION_SCOPE_REQUIRED");const full=input.packageId==="assets";
 const kind=full?"package-obligations-base":input.packageId==="assets-preventive"?"package-obligations-preventive":"package-obligations-parts";
 const facts=(await nativeAssetsReadAll<{kind:string;id:string;version:number;state:string;pending:boolean}>(kind,{companyId:input.companyId,isBase:full},database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"assets",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
