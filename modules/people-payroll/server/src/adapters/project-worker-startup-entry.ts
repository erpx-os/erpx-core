import 'server-only';
import {createHash} from 'node:crypto';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {loadIamAuthority} from '@erpx/identity-access-server/public/iam-store';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-boundary-client';
import {workerStartupSourcePolicy,type WorkerStartupConsumer} from '@erpx/people-payroll-server/adapters/project-worker-startup-source-sql';
import {moduleRegistry} from '@erpx/platform-catalogue/module-registry';
import {isReleaseModule} from '@erpx/platform-shared-ui/lib/hospitality-rollout';
import {engineeringVerificationPredicate} from '@erpx/platform-administration-server/public/engineering-verification';
import artifact from '@erpx/platform-catalogue/release-artifact.json';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
const expectedReleaseModules:Record<string,boolean>={projects:false,learning:false,people_payroll:true};
export type ProjectWorkerProductScope={companyId:string;branchId:string|null;departmentId:string|null;userId:string;assignmentId:string;assignmentVersion:number;role:string;sessionId:string;beta?:boolean};
/** Exact HR preparation only. No Projects discovery, roles or Work context are
 * manufactured from the target or the included reference capability. */
export async function workerStartupProductEntry(database:SqlDatabase,scope:ProjectWorkerProductScope,target:{personId?:string},consumer:WorkerStartupConsumer){
 const policy=workerStartupSourcePolicy(consumer),projectWorkerCapabilities=policy.capabilities;
 if(scope.beta||scope.branchId||scope.departmentId||!scope.sessionId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 let iam:Awaited<ReturnType<typeof loadIamAuthority>>;try{iam=await loadIamAuthority(database,scope.companyId,scope.userId,scope.role,scope.sessionId);}catch(error){if(error instanceof ApiError&&[401,403].includes(error.status))return null;throw error;}
 if(!iam.permissions.includes('people.manage')||!iam.permissions.includes('organization.manage'))return null;
 const access=await readPurchasedAccesses(database,'enforced',scope.companyId,projectWorkerCapabilities);if(!projectWorkerCapabilities.every(cap=>access[cap].history))return null;
 const scheduledEngineering=(moduleId:string)=>moduleRegistry.some(module=>module.id===moduleId)?engineeringVerificationPredicate('engineering_subject.company_id'):'FALSE';
 const engPredicates=policy.releases.map(moduleId=>scheduledEngineering(moduleId));
 const releaseFlagsOk=policy.releases.every(moduleId=>isReleaseModule(moduleId)===expectedReleaseModules[moduleId]);
 const production=process.env.NODE_ENV==='production';
 /** Every production shape is planned in Rust: the fixed unbuilt segment,
  * the built segment (release literal stamped from the same compiled
  * artifact; planner fails closed while unbuilt) and the
  * engineering-attestation segment (the identical non-FALSE predicate for
  * every scheduled release, re-validated and reconstructed
  * identity-exact by the Rust planner). The dispatch below is the exact
  * gate each kind was censused under; a mixed shape (unreachable with the
  * current catalogue) fails closed. */
 const prodEng=production&&releaseFlagsOk&&engPredicates[0]!=='FALSE'&&engPredicates.every(predicate=>predicate===engPredicates[0]);
 const prodBuilt=production&&artifact.softwareVersion!=='unbuilt'&&releaseFlagsOk&&engPredicates.every(predicate=>predicate==='FALSE');
 const nativeKind=process.env.NODE_ENV!=='production'?(consumer==='projects'?'people_payroll_rd_project_worker_startup_entry_dev_projects':'people_payroll_rd_project_worker_startup_entry_dev_learn'):artifact.softwareVersion==='unbuilt'&&policy.releases.every(moduleId=>scheduledEngineering(moduleId)==='FALSE'&&isReleaseModule(moduleId)===expectedReleaseModules[moduleId])?(consumer==='projects'?'people_payroll_rd_project_worker_startup_entry_prod_unbuilt_projects':'people_payroll_rd_project_worker_startup_entry_prod_unbuilt_learn'):null;
 const binds=[scope.companyId,scope.assignmentId,scope.userId,scope.role,scope.assignmentVersion,scope.sessionId,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.userId,scope.role,target.personId??null,target.personId??null];
 const planned=nativeKind?{kind:nativeKind,values:binds}:prodEng?{kind:consumer==='projects'?'people_payroll_rd_project_worker_startup_entry_prod_eng_projects':'people_payroll_rd_project_worker_startup_entry_prod_eng_learn',values:[...binds,engPredicates[0]]}:prodBuilt?{kind:consumer==='projects'?'people_payroll_rd_project_worker_startup_entry_prod_built_projects':'people_payroll_rd_project_worker_startup_entry_prod_built_learn',values:binds}:null;
 if(!planned)throw new ApiError(503,'PEOPLE_PAYROLL_NATIVE_READ_UNAVAILABLE','The native People Payroll read service is unavailable.');
 const current=(await nativePeoplePayrollReadAll<Record<string,unknown>>(planned.kind,planned.values,database)).results[0]??null;
 return current?{revision:createHash('sha256').update(JSON.stringify([scope.companyId,target.personId??null,scope.assignmentId,scope.assignmentVersion,scope.role,iam.identityVersion,iam.roleRevision,iam.hrAppointmentVersion,...projectWorkerCapabilities.map(cap=>access[cap].revision)])).digest('hex'),purchasePurpose:'history' as const}:null;
}

export const projectWorkerStartupProductEntry=(database:SqlDatabase,scope:ProjectWorkerProductScope,target:{personId?:string}={})=>workerStartupProductEntry(database,scope,target,'projects');
