import "server-only";
import {nativeFinanceLock} from './native-finance-lock';
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertPeoplePackageObligationSources} from "@erpx/people-payroll-server/public/package-obligations";
import {nativeFinanceReadAll} from './native-finance-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockPeopleFinancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await nativeFinanceLock('finance_lock_money_people_share', [], database));sources.set(database,companyId);}
/** Only actual People money sources are inspected. Delivered reviewed Time/OT
 * has no payable itself; later Payroll settlement stays with that owner and
 * cannot force buying Payroll to end Workforce. No arbitrary source label can
 * make an unrelated journal into a settled People transaction. */
export async function peopleFinancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("PEOPLE_FINANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertPeoplePackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="finance"||!["people","people-workforce"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("PEOPLE_FINANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeFinanceReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>('finance_rd_people_package_obligations',[input.companyId,input.packageId==='people'],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"finance",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
