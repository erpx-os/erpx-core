import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {planLearningKind} from "./native-learning-plan";
import {executeNativeAll,nativeStatement} from "@erpx/platform-runtime-server/public/native-plan";
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockLearningPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);
 await nativeStatement(database,await planLearningKind('learning_lock_package_obligation_sources',[])).run();
 sources.set(database,companyId);
}
export function assertLearningPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){
 owner.assertActiveTransaction(database);
 if(sources.get(database)!==companyId)throw Error("LEARNING_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
}
/** Raw lineage remains visible even when the source is broken, inactive or
 * absent from the current user's Work. These are owner facts, never a UI list. */
export async function learningPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertLearningPackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="learning"||input.packageId!=="learn"||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)
  throw Error("LEARNING_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await executeNativeAll<{kind:string;id:string;version:number;state:string;pending:boolean}>(database,await planLearningKind('learning_rd_package_obligations',[input.companyId]))).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"learning",observedAt:input.now,
  revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),
  outstanding:facts.filter(fact=>fact.pending).length};
}
