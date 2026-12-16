import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import { PP_LOCK_TABLE_BENEFIT_PAYROLL, ppLockRows } from './pp-lock-tail-r68-native';
import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertBenefitPackageObligationSources} from "@erpx/benefits-server/public/package-obligations";

type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockBenefitPeoplePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await ppLockRows(PP_LOCK_TABLE_BENEFIT_PAYROLL, [], database, companyId);sources.set(database,companyId);}
export function assertBenefitPeoplePackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error("BENEFIT_PEOPLE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertBenefitPackageObligationSources(owner,database,companyId);}
export async function benefitPeoplePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertBenefitPeoplePackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="people_payroll"||input.packageId!=="people-benefits"||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("BENEFIT_PEOPLE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativePeoplePayrollReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>('people_payroll_rd_benefits_package_obligations',[input.companyId],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"people_payroll",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
