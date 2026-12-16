import "server-only";
import {nativeFinanceLock} from './native-finance-lock';
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertAssetPackageObligationSources} from "@erpx/assets-server/public/package-obligations";
import {assertMaintenancePackageObligationSources} from "@erpx/maintenance-server/adapters/package-obligations";
import {maintenanceSettlementInventoryReadLocks} from "@erpx/inventory-server/public/maintenance-settlement-sources";
import {nativeFinanceReadAll} from './native-finance-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockAssetsFinancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await nativeFinanceLock('finance_lock_assets_share', [], database));await database.batch(maintenanceSettlementInventoryReadLocks(database));sources.set(database,companyId);}
/** Pre-registration Finance assets have no persisted purchase-owner tag. Keep
 * their native unresolved recognition/depreciation conservative; never infer
 * settlement from an unrelated current Finance purchase or source label. */
export async function assetsFinancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("ASSETS_FINANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertAssetPackageObligationSources(owner,database,input.companyId);assertMaintenancePackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="finance"||!["assets","assets-preventive","assets-parts-costs"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("ASSETS_FINANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeFinanceReadAll('finance_rd_assets_package_obligations',[input.companyId,input.packageId],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"finance",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.length};
}
