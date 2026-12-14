import "server-only";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {executeNativeFirst} from "@erpx/platform-runtime-server/public/native-plan";
import {nativeTalentPlan} from "./native-talent-read";
import {talentPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
type MetricHistory={"open-requisitions":boolean,"application-stage-counts":boolean};
/** Native successor of the retired `talentMetricHistoryAccess` gate. The
 * enforcement mode stays an environment fact; in enforced mode the current
 * reviewer authority is the unchanged `talent_rd_metric_authority` plan and
 * each capability's purchased history is the `talent_rd_metric_history` plan
 * (`recruit.positions` / `recruit.applications`), replacing the TypeScript
 * purchased-access purchase read. Non-enforced modes admit both. */
async function talentMetricVerdict(database:SqlDatabase,actor:WorkContext):Promise<{mode:Awaited<ReturnType<typeof talentPackageEnforcementMode>>,history:MetricHistory}>{
 const mode=await talentPackageEnforcementMode();
 if(mode!=="enforced")return {mode,history:{"open-requisitions":true,"application-stage-counts":true}};
 const current=hasModuleAccess(actor.modules,"talent")&&hasPermission(actor,"records.read")&&hasPermission(actor,"records.review")&&!!(await executeNativeFirst<{allowed:boolean}>(database,await nativeTalentPlan("talent_rd_metric_authority",[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId])))?.allowed;
 if(!current)return {mode,history:{"open-requisitions":false,"application-stage-counts":false}};
 const purchased=await executeNativeFirst<{positions_history:boolean,applications_history:boolean}>(database,await nativeTalentPlan("talent_rd_metric_history",[actor.companyId]));
 return {mode,history:{"open-requisitions":!!purchased?.positions_history,"application-stage-counts":!!purchased?.applications_history}};
}
export async function talentMetricHistoryAccessFromNative(database:SqlDatabase,actor:WorkContext):Promise<MetricHistory>{
 return (await talentMetricVerdict(database,actor)).history;
}
// The exec evidence-search and metric-row reads no longer consume this
// gate: the mounted native evidence router runs the same authority and
// history witnesses inside its owner unit (native_talent_exec), with the
// enforcement mode carried as a header. This file keeps only the
// history-access verdict for the metric catalogue caller.
