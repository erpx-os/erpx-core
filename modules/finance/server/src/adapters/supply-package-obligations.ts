import "server-only";
import {nativeFinanceLock} from './native-finance-lock';
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertSupplyProcurementPackageObligationSources} from "@erpx/procurement-server/public/package-obligations";
import {assertSupplyInventoryPackageObligationSources} from "@erpx/inventory-server/public/supply-package-obligations";
import {nativeFinanceReadAll} from './native-finance-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockSupplyFinancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await nativeFinanceLock('finance_lock_invoices_supply_share', [], database));sources.set(database,companyId);}
/** Only actual purchasing receipt/bill/return relationships establish a Supply
 * duty. Raw invalid/missing/legacy captures stay pending; unrelated Sales and
 * Finance records cannot be manufactured into an outstanding owner balance. */
export async function supplyFinancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("SUPPLY_FINANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertSupplyProcurementPackageObligationSources(owner,database,input.companyId);assertSupplyInventoryPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="finance"||!["supply","supply-quality","supply-advanced"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("SUPPLY_FINANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeFinanceReadAll<{kind:string;id:string;fact:unknown;pending:boolean|null}>('finance_rd_supply_package_obligations',[input.companyId,input.packageId==="supply",input.packageId==="supply-quality",input.packageId==="supply-advanced"],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"finance",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending!==false).length};
}
