import "server-only";
import {nativeFinanceLock} from './native-finance-lock';
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertBenefitPeoplePackageObligationSources} from "@erpx/people-payroll-server/public/benefits-package-obligations";
import {nativeFinanceReadAll} from './native-finance-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockBenefitFinancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await nativeFinanceLock('finance_lock_journals_benefits_share', [], database));sources.set(database,companyId);}
/** Benefits delivers its exact immutable input to Payroll. It neither owns
 * unrelated payroll/payments nor requires a new Payroll or Finance purchase. */
export async function benefitFinancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("BENEFIT_FINANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertBenefitPeoplePackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="finance"||input.packageId!=="people-benefits"||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("BENEFIT_FINANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeFinanceReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>('finance_rd_benefits_package_obligations',[input.companyId],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"finance",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
