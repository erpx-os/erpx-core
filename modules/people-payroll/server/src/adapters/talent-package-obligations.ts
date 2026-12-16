import { PP_LOCK_TABLE_TALENT_PACKAGE, ppLockRows } from './pp-lock-tail-r68-native';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertTalentPackageObligationSources} from "@erpx/talent-server/public/package-obligations";
import {talentHireSettlementMoneyReadLocks} from "@erpx/finance-server/public/talent-hire-settlement-sources";
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockTalentPeoplePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await ppLockRows(PP_LOCK_TABLE_TALENT_PACKAGE, [], database, companyId);await database.batch(talentHireSettlementMoneyReadLocks(database));sources.set(database,companyId);}
/** The original immutable delivery receipt ends Recruitment's HR handoff.
 * Later People onboarding and compensation review remain with the HR owner. */
export async function talentPeoplePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("TALENT_PEOPLE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertTalentPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="people_payroll"||input.packageId!=="recruit"||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("TALENT_PEOPLE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativePeoplePayrollReadAll<{kind:string;id:string;version:number;state:string;pending:boolean}>('people_payroll_rd_talent_package_obligations',[input.companyId],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"people_payroll",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
