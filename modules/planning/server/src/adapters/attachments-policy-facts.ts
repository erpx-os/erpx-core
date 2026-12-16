import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePlanningReadFirst} from "./native-planning-read";
/** Fixed Planning attachment target descriptor. The closed target type selects
 * the one native plan; this adapter never composes SQL. */
export function policyPlanningFacts(db:SqlDatabase){return {readDescriptor:(facts:{targetId:string;companyId:string;targetType:string;})=>{
 if(facts.targetType!=="planning_scenario")return Promise.resolve(null);
 return nativePlanningReadFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number; }>("attachments.planning-scenario-descriptor",[facts.targetId,facts.companyId],db);
}}}
