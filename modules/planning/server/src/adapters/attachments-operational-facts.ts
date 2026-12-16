import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {TargetRow} from "@erpx/files-server/public/contracts/attachments-operational";
import {nativePlanningReadFirst} from "./native-planning-read";
/** Remaining operational Planning attachment facts. The closed target set is
 * empty for guard/version step (the service family owns planning_scenario), and
 * the module-scoped row read is the one fixed native descriptor plan. */
export function OperationalAttachmentPlanningFacts(db:SqlDatabase){return {
readModuleScoped:(facts:{targetType:string;targetId:string;companyId:string;})=>facts.targetType==="planning_scenario"
  ? nativePlanningReadFirst<TargetRow>("attachments.planning-scenario-operational",[facts.targetId,facts.companyId],db)
  : Promise.resolve(null),
versionGuard:(_commandId:string,_targetType:string,_targetId:string,_companyId:string,_version:number,_index:number):SqlStatement|null=>null,
versionStep:(_targetType:string,_targetId:string,_expectedVersion:number,_now:number):SqlStatement|null=>null
};}
