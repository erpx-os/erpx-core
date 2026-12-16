import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {benefitEligibilitySettlementLocks} from "@erpx/learning-server/public/benefit-source-facts";
import {nativeBenefitLock,nativeBenefitReadAll} from "@erpx/benefits-server/adapters/native-benefit-read";
import {benefitSettlementEvents} from "./native-lane-settlement/client";

type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockBenefitPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);
 await database.batch([nativeBenefitLock(database,"benefits_lk_package_obligations_share"),...benefitEligibilitySettlementLocks(database)]);
 sources.set(database,companyId);
}
export function assertBenefitPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error("BENEFIT_PACKAGE_OBLIGATION_SOURCE_REQUIRED");}
/** The settlement facts and event history are owned by the native owner route;
 * no TypeScript SQL remains for either statement in this adapter. */
export async function benefitPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertBenefitPackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="benefits"||input.packageId!=="people-benefits"||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("BENEFIT_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativeBenefitReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>("benefits_rd_package_obligation_facts",[input.companyId,input.now],database)).results;
 // Event history is immutable and now read solely by the native owner route.
  const events=await benefitSettlementEvents(input.companyId);
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"benefits",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts,events:events.results})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
