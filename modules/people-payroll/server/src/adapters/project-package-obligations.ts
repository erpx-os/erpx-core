import { PP_LOCK_TABLE_LIFECYCLE_COMMAND, ppLockRows } from './pp-lock-tail-r68-native';
import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertProjectPackageObligationSources} from "@erpx/projects-server/public/package-obligations";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockProjectPeoplePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await ppLockRows(PP_LOCK_TABLE_LIFECYCLE_COMMAND, [], database, companyId);sources.set(database,companyId);}
/** References supporting ongoing Project work need a real Company worker.
 * Closed delivery retains the original identifiers even after employment ends. */
export async function projectPeoplePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("PROJECT_PEOPLE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertProjectPackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="people_payroll"||!["projects","projects-costs"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("PROJECT_PEOPLE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativePeoplePayrollReadAll<{kind:string;id:string;pending_reference:boolean;pending:boolean}>('people_payroll_rd_project_package_facts',[input.companyId,input.packageId==='projects'],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"people_payroll",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts,workerSources:(await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_project_package_sources',[input.companyId],database)).results})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
