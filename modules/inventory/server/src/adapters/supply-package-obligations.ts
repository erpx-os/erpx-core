import {recordAttachmentVersionSourceReadLocks} from "@erpx/files-server/public/record-version-receipts";
import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {qualityPurchaseSourceReadLocks} from "@erpx/quality-server/public/purchase-sources";
import {nativeInventoryLock,nativeInventoryReadAll} from './native-inventory-read';

type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockSupplyInventoryPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);
 await database.batch(await qualityPurchaseSourceReadLocks(database));
 await database.batch(recordAttachmentVersionSourceReadLocks(database));
 await database.batch(await nativeInventoryLock('inventory_lock_supply_package_obligations',[],database));
 sources.set(database,companyId);
}
export function assertSupplyInventoryPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){
 owner.assertActiveTransaction(database);
 if(sources.get(database)!==companyId)throw Error("SUPPLY_INVENTORY_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
}
/** Native Supply documents remain obligations until their original decisions
 * and quantity/value effects agree. Retained positive Stock is not unfinished
 * work. Only proven Sales-return disposal is delegated to the Sales owner.
 *
 * The statement is planned by the native read registry
 * (`inventory_rd_supply_package_obligations`) and executed on the
 * caller's open unit by `nativeInventoryReadAll`, so it observes the
 * Commercial dispatcher's uncommitted effects in its serializable
 * transaction, exactly as the retired TypeScript literal did.
 */
export async function supplyInventoryPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertSupplyInventoryPackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="inventory"||!["supply","supply-quality","supply-advanced"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("SUPPLY_INVENTORY_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeInventoryReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>('inventory_rd_supply_package_obligations',[input.companyId,input.packageId==="supply",input.packageId==="supply-quality",input.packageId==="supply-advanced"],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"inventory",observedAt:input.now,
 revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending!==false).length};
}
