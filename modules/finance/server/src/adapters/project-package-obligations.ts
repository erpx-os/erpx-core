import "server-only";
import {nativeFinanceLock} from './native-finance-lock';
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertProjectPackageObligationSources} from "@erpx/projects-server/public/package-obligations";
import {nativeFinanceReadAll} from './native-finance-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockProjectFinancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await nativeFinanceLock('finance_lock_journals_accounts_share', [], database));sources.set(database,companyId);}
/** Allocations reference existing independently posted expense; they neither
 * own that journal nor turn unrelated Finance work into Project obligations. */
export async function projectFinancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("PROJECT_FINANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertProjectPackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="finance"||!["projects","projects-costs"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("PROJECT_FINANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeFinanceReadAll<{id:string;version:number;state:string;journal_id:string|null;journal_version:number|null;pending:boolean}>('finance_rd_project_package_obligations',[input.companyId],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"finance",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
