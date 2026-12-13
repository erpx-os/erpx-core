import "server-only";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {nativeAssetsPlan,nativeAssetsReadFirst} from "./native-assets-read";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {assetsPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
const metrics={"active-assets":{module:"assets",table:"operational_assets",capability:"assets.register"},"asset-condition-location":{module:"assets",table:"operational_assets",capability:"assets.register"},"asset-retirements":{module:"assets",table:"operational_assets",capability:"assets.register"},"open-work-orders":{module:"maintenance",table:"maintenance_work_orders",capability:"assets.maintenance"},"blocked-maintenance":{module:"maintenance",table:"maintenance_work_orders",capability:"assets.maintenance"},"asset-downtime":{module:"maintenance",table:"maintenance_work_orders",capability:"assets.downtime"}} as const;
type AssetMetricId=keyof typeof metrics;
export async function assetMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await assetsPackageEnforcementMode(),access=await readPurchasedAccesses(database,mode,actor.companyId,["assets.register","assets.maintenance","assets.downtime"]);if(mode!=="enforced")return Object.fromEntries(Object.keys(metrics).map(id=>[id,true]));
 const probe=await nativeAssetsReadFirst<{allowed:boolean}>("asset-metric-permission",{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId},database),current=hasPermission(actor,"records.read")&&!!probe?.allowed;
 return Object.fromEntries(Object.entries(metrics).map(([id,definition])=>[id,current&&hasModuleAccess(actor.modules,definition.module)&&access[definition.capability].history]));
}
/** Aggregate values and paginated source facts use the same owner rows and
 * current purchase. Source callbacks recheck before reusing their SQL snapshot.
 * The owner registry plans the exact open or enforced source statement per
 * source table (lane 915); this adapter composes no SQL. Callers consume
 * `args` as the mode discriminator and plan binds; `sql` is the Rust-planned
 * statement, byte-identical to the retired TypeScript composition. */
export async function assetMetricSource(database:SqlDatabase,actor:WorkContext,id:string){
 const definition=metrics[id as AssetMetricId];if(!definition)throw new ApiError(422,"METRIC_UNSUPPORTED","This Assets metric has no owner source.");
 if(!(await assetMetricHistoryAccess(database,actor))[id])throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","This metric requires purchased Assets history and current source authority.");
 const assetsTable=definition.table==="operational_assets",enforced=await assetsPackageEnforcementMode()==="enforced";
 const kind=enforced
  ? assetsTable?"asset-metric-source-enforced-operational-assets":"asset-metric-source-enforced-maintenance-work"
  : assetsTable?"asset-metric-source-open-operational-assets":"asset-metric-source-open-maintenance-work";
 const planned=await nativeAssetsPlan(kind,enforced?{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role}:{});
 return {sql:planned.sql,args:[...planned.values] as (string|number|null)[]};
}
