import "server-only";
import {createHash} from "node:crypto";
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {talentSettlementPlacementReadLocks} from "@erpx/organization-server/public/talent-settlement-sources";
import {executeNativeAll} from "@erpx/platform-runtime-server/public/native-plan";
import {nativeTalentPlan} from "./native-talent-read";
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockTalentPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);await executeNativeAll(database,await nativeTalentPlan("talent_rd_package_obligation_locks",[]));await database.batch(talentSettlementPlacementReadLocks(database));sources.set(database,companyId);
}
export function assertTalentPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error("TALENT_PACKAGE_OBLIGATION_SOURCE_REQUIRED");}
export async function talentPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertTalentPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=="talent"||input.packageId!=="recruit"||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("TALENT_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await executeNativeAll<{kind:string;id:string;version:number;state:string;pending:boolean}>(database,await nativeTalentPlan("talent_rd_package_obligation_facts",[input.companyId]))).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"talent",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
