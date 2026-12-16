import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {lockProjectTaskSettlementSources} from "@erpx/operations-server/public/project-package-obligation-sources";
import {nativeProjectLock,nativeProjectReadAll} from './native-projects-read';
/** r19 retained lock-bearing remainder: the three read fragments below
 * (row-source prefix, receipt-event proof, fact-union arm) are settlement
 * sources, textually lock-free but semantically lock-gated. Every consumer
 * must first run lockProjectPackageObligationSources, which takes the native
 * `projects_lock_package_obligations` table lock plus the Operations task
 * settlement locks and records the database/company pair; reads assert that
 * gate before running. Do not move these fragments into the lock-free
 * read-head contract or relax the lock without explicit instruction: the
 * shared settlement snapshot is the lock's semantics. */
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockProjectPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);
 await (await nativeProjectLock('projects_lock_package_obligations',[],database)).run();
 await lockProjectTaskSettlementSources(database);sources.set(database,companyId);
}
export function assertProjectPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){
 owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error("PROJECT_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
}
export async function projectPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertProjectPackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="projects"||!["projects","projects-costs"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("PROJECT_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeProjectReadAll<{kind:string;id:string;version:number;state:string;pending:boolean}>('projects_rd_package_obligations',[input.companyId,input.packageId==='projects'],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"projects",observedAt:input.now,
 revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
