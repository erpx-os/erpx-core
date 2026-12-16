import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {assertPeoplePackageObligationSources} from "@erpx/people-payroll-server/public/package-obligations";
import {nativeBenefitLock,nativeBenefitReadAll} from "@erpx/benefits-server/adapters/native-benefit-read";
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockPeopleBenefitsPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await nativeBenefitLock(database,"benefits_lk_people_package_obligations_share").run();sources.set(database,companyId);}
/** Benefits owns reviewed elections and immutable Payroll deliveries. Its
 * schema has no Roster/Time/Leave/Overtime source FK: unrelated elections cannot
 * block the Workforce add-on. Actual rows still participate in the revision.
 * Base People retains pending review and future monetary coverage duties. */
export async function peopleBenefitsPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error("PEOPLE_BENEFITS_PACKAGE_OBLIGATION_SOURCE_REQUIRED");assertPeoplePackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="benefits"||!["people","people-workforce"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("PEOPLE_BENEFITS_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeBenefitReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>("benefits_rd_people_package_obligations",[input.companyId,input.packageId==='people',input.now],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"benefits",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
