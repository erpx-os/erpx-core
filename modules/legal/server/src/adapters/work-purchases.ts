import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {legalPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {visibility} from "@erpx/legal-server/adapters/legal/access";
import {legalReadScope} from "@erpx/legal-server/adapters/purchases";
import {legalKindCapability} from "@erpx/legal-server/domain/purchases";
import type {LegalKind} from "@erpx/legal-server/domain/model";
import {scheduledFeaturePredicate} from "@erpx/pms-server/public/feature-availability";
import {engineeringVerificationPredicate,engineeringVerificationContext} from "@erpx/platform-administration-server/public/engineering-verification";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {nativeLegalReadAll} from './native-legal-read';
/* retire.legal.next-read-family-16: TRUE work kinds splice the scheduled segment as a trailing validated bind; both planners validate+strip it (id-list slot unchanged). */
const WORK_TRUE_KINDS={n:{enf:'legal_rd_work_rows_n_enf',mgr:'legal_rd_work_rows_n_mgr'},r:{enf:'legal_rd_work_rows_r_enf',mgr:'legal_rd_work_rows_r_mgr'}} as const;
const WORK_PROD_KINDS={n:{enf:'legal_rd_work_rows_n_enf_prod',mgr:'legal_rd_work_rows_n_mgr_prod'},r:{enf:'legal_rd_work_rows_r_enf_prod',mgr:'legal_rd_work_rows_r_mgr_prod'}} as const;
const WORK_BUILT_KINDS={n:{enf:'legal_rd_work_rows_n_enf_built',mgr:'legal_rd_work_rows_n_mgr_built'},r:{enf:'legal_rd_work_rows_r_enf_built',mgr:'legal_rd_work_rows_r_mgr_built'}} as const;
const WORK_ENG_KINDS={n:'legal_rd_work_rows_n_eng',r:'legal_rd_work_rows_r_eng'} as const;
/** Re-resolve native identifiers after shared Flow enrichment. An enrichment
 * cannot restore missing-source work or elevate a history-only decision. */
export async function filterLegalPurchasedWork(database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 if(await legalPackageEnforcementMode()!=="enforced"||!items.some(item=>item.type==="legal"))return items;
 if(!hasPermission(actor,"legal.read"))return items.filter(item=>item.type!=="legal");
 const purchase=await legalReadScope(database,actor),scope=visibility(actor),ids=items.filter(item=>item.type==="legal").map(item=>item.id);
 const scheduledWork=scheduledFeaturePredicate('i.company_id','legal'),workManager=!actor.branchId&&!actor.departmentId&&hasPermission(actor,'legal.manage'),workVis=actor.role==='legal_requester'?'r':'n';
 const prodWork=process.env.NODE_ENV==='production'&&engineeringVerificationPredicate('engineering_subject.company_id')==='FALSE'&&scheduledWork.startsWith('EXISTS(')&&scheduledWork.includes("FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'")&&scheduledWork.includes('AND FALSE ELSE');
 const workKind=scheduledWork==='TRUE'&&purchase.where.endsWith(workManager?"OR i.kind IN ('rule','template'))":'AND TRUE')?WORK_TRUE_KINDS[workVis][workManager?'mgr':'enf']:prodWork&&purchase.where.endsWith(workManager?`(${scheduledWork} OR i.kind IN ('rule','template'))`:`AND ${scheduledWork}`)?WORK_PROD_KINDS[workVis][workManager?'mgr':'enf']:null;
 const builtWork=process.env.NODE_ENV==='production'&&engineeringVerificationPredicate('engineering_subject.company_id')==='FALSE'&&scheduledWork.startsWith('EXISTS(')&&scheduledWork.includes("FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'")&&scheduledWork.includes('company_release_acceptances')&&/release\.software_version='release-[0-9a-f]{64}'/.test(scheduledWork);
 const builtKind=!workKind&&builtWork&&purchase.where.endsWith(workManager?`(${scheduledWork} OR i.kind IN ('rule','template'))`:`AND ${scheduledWork}`)?WORK_BUILT_KINDS[workVis][workManager?'mgr':'enf']:null;
 const engKind=!workKind&&!builtKind&&engineeringVerificationContext()&&scheduledWork.includes('engineering_verification_contexts')&&purchase.where.endsWith(workManager?`(${scheduledWork} OR i.kind IN ('rule','template'))`:`AND ${scheduledWork}`)?WORK_ENG_KINDS[workVis]:null;
 const rows=(workKind?await nativeLegalReadAll<{work_id:string;source:string;kind:LegalKind;can_edit:boolean}>(workKind,[actor.userId,ids.join(','),...scope.values,scheduledWork],database):builtKind?await nativeLegalReadAll<{work_id:string;source:string;kind:LegalKind;can_edit:boolean}>(builtKind,[actor.userId,ids.join(','),...scope.values,scheduledWork],database):engKind?await nativeLegalReadAll<{work_id:string;source:string;kind:LegalKind;can_edit:boolean}>(engKind,[actor.userId,ids.join(','),...scope.values,workManager?'mgr':'enf',scheduledWork],database):(()=>{throw new ApiError(500,'NATIVE_LEGAL_READ_PLAN_INVALID','The native Legal read plan was invalid.');})()).results,map=new Map(rows.map(row=>[row.work_id,row]));
 return items.flatMap(item=>{if(item.type!=="legal")return [item];const source=map.get(item.id);if(!source)return [];const flags=purchase.purchases?.[legalKindCapability(source.kind)],canAct=Boolean(flags&&(source.source==='record'?flags.newWork:flags.settleExisting)&&(source.source!=='approval'||purchase.purchases?.['legal.documents']?.settleExisting)&&(source.source!=='task'||purchase.purchases?.['legal.obligations']?.settleExisting)&&(source.source==='approval'?hasPermission(actor,'legal.approve'):source.can_edit&&hasPermission(actor,'legal.edit')));return canAct?[item]:[{...item,canAct:false,actionKind:"work" as const,queue:item.queue==="completed"?"completed" as const:"waiting" as const,nextAction:"Review retained Legal source",flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined,relationships:(item.relationships??[]).filter(value=>!["assigned","approval"].includes(value))}];});
}
