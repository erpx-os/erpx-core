import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {projectsPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {nativeProjectReadFirst} from './native-projects-read';
const capabilities={projects:"projects.wbs","overdue-project-milestones":"projects.wbs","project-dependency-blockers":"projects.wbs","project-actual-hours":"projects.time","project-posted-cost":"projects.costs"} as const;
type ProjectMetric=keyof typeof capabilities;
export async function projectMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await projectsPackageEnforcementMode(),access=await readPurchasedAccesses(database,mode,actor.companyId,[...new Set(Object.values(capabilities))]);
 if(mode!=="enforced")return Object.fromEntries(Object.keys(capabilities).map(id=>[id,true])) as Record<ProjectMetric,boolean>;
 const permissions=["records.read","finance.read"],current=new Map<string,boolean>();
 for(const permission of permissions)current.set(permission,hasPermission(actor,permission)&&!!(await nativeProjectReadFirst<{allowed:boolean}>('projects_rd_metric_assignment_authority',[actor.assignmentId,actor.userId,actor.role,permission,actor.companyId,actor.branchId,actor.departmentId],database))?.allowed);
 return Object.fromEntries(Object.entries(capabilities).map(([id,capability])=>[id,access['projects.wbs'].history&&access[capability].history&&current.get('records.read')&&(id!=="project-posted-cost"||current.get('finance.read'))])) as Record<ProjectMetric,boolean>;
}
async function requireProjectMetricPurchase(database:SqlDatabase,actor:WorkContext,id:string){if(!(await projectMetricHistoryAccess(database,actor))[id as ProjectMetric])throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","This Project metric requires its purchased source history and current source authority.");}
/** Enforced-arm bind prefix for the Rust-owned executive metric and
 * evidence kinds. The retired TypeScript-composed source SQL was never
 * executed: every consumer reads only `args` (length selects the open vs
 * enforced Rust kind, whose registry SQL owns the purchase, assignment and
 * scheduled predicates). Bind order is unchanged; the purchase and IAM
 * checks above still run before any owner LIMIT in Rust. */
export async function projectMetricSource(database:SqlDatabase,actor:WorkContext,id:string){
 await requireProjectMetricPurchase(database,actor,id);if(await projectsPackageEnforcementMode()!=="enforced")return {args:[] as unknown[]};
 const cost=id==='project-posted-cost';
 return {args:[actor.assignmentId,actor.userId,actor.role,...(cost?[actor.assignmentId,actor.userId,actor.role]:[])]};
}
