import "server-only";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {manufacturingPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {requireManufacturingPurchasedRead,manufacturingSourceAccess} from "@erpx/manufacturing-server/adapters/purchases";
/** Native-gate shim: the aggregate reads are owner RD_METRIC_* plans
 * (enforced variants carry the purchased-source predicates in Rust).
 * This retained carrier only runs the purchased-read gate and reports
 * enforced args for the executive consumers' kind selection. */
export async function manufacturingMetricSource(database:SqlDatabase,actor:WorkContext,id:string){
 const planning=["planning-shortage-scenarios","proposed-planning-recommendations","capacity-feasible-recommendations"].includes(id),cost=id==="production-cost",capabilities=planning?["planning.basic"]:cost?["manufacturing.costs","finance.production-costing"]:["manufacturing.execution"];
 await requireManufacturingPurchasedRead(database,actor,{module:planning?"planning":"manufacturing",capabilities});
 const enforced=await manufacturingPackageEnforcementMode()==="enforced";
 return {args:enforced?[actor.departmentId,actor.assignmentId,actor.userId,actor.role] as (string|number|null)[]:[] as (string|number|null)[]};
}

export async function manufacturingMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const ids={"completed-manufacturing-orders":{module:"manufacturing",capabilities:["manufacturing.execution"]},"manufacturing-orders-with-scrap":{module:"manufacturing",capabilities:["manufacturing.execution"]},"production-cost":{module:"manufacturing",capabilities:["manufacturing.costs","finance.production-costing"]},"planning-shortage-scenarios":{module:"planning",capabilities:["planning.basic"]},"proposed-planning-recommendations":{module:"planning",capabilities:["planning.basic"]},"capacity-feasible-recommendations":{module:"planning",capabilities:["planning.basic"]}} as const;
 const result:Record<string,boolean>={};for(const [id,definition] of Object.entries(ids)){if(await manufacturingPackageEnforcementMode()!=="enforced"){result[id]=true;continue;}if(!actor.modules.includes(definition.module)){result[id]=false;continue;}try{result[id]=Boolean((await manufacturingSourceAccess(database,actor,{module:definition.module,capabilities:definition.capabilities}))?.history);}catch(error){if(error instanceof ApiError&&error.status===403){result[id]=false;continue;}throw error;}}
 return result;
}
