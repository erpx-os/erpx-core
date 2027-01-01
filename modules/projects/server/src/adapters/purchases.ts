import "server-only";
import {randomUUID} from "node:crypto";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {StaffActor,StaffPerson} from "@erpx/operations-server/public/staff-policy";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {isTransactionalSqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {lockQueuedCommandAuthority} from "@erpx/identity-access-server/public/queued-command-authority";
import {StaffPolicyIdentityAccessFacts} from "@erpx/identity-access-server/public/operations-staff-policy-facts";
import {projectWorkerReferenceSourceReadLocks,projectWorkerReferenceWitness} from "@erpx/people-payroll-server/public/project-worker-references";
import {projectTaskSourceReadLocks} from "@erpx/operations-server/public/project-source-locks";
import {workContextGuards,financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {readPurchasedAccesses, checkPurchasedCapability, companyPurchaseReadLocks, primePurchaseBoundary, purchaseCommandFailure, runPurchaseBoundary} from "@erpx/commercial-server/public/purchase-boundary-client";
import {projectsPackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {isNativeWorkflowWrite} from "@erpx/workflow-server/public/native-workflow-evidence";
import {projectMemberRows} from "@erpx/projects-server/adapters/work-ui-staff-facts";
import {nativeProjectLock,nativeProjectReadFirst} from './native-projects-read';

type ProjectCapability="projects.wbs"|"projects.tasks"|"projects.time"|"projects.handover"|"projects.costs";
type ProjectPurchaseTarget={kind:"milestone"|"work_log"|"allocation"|"handoff";id:string}|{kind:"work_date";date:string}|{kind:"cost_line";id:string};
type Source={id:string;company_id:string;branch_id:string|null;department_id:string|null;owner_user_id:string};
async function targetImage(database:SqlDatabase,actor:StaffActor,projectId:string,target:ProjectPurchaseTarget){
 const [kind,values]:[string,unknown[]]=target.kind==='milestone'?['projects_rd_purchase_target_milestone',[actor.companyId,target.id]]
  :target.kind==='work_log'?['projects_rd_purchase_target_work_log',[actor.companyId,target.id]]
  :target.kind==='work_date'?['projects_rd_purchase_target_work_date',[actor.companyId,projectId,target.date,actor.userId]]
  :target.kind==='allocation'?['projects_rd_purchase_target_allocation',[actor.companyId,target.id]]
  :target.kind==='cost_line'?['projects_rd_purchase_target_cost_line',[actor.companyId,projectId,target.id]]
  :['projects_rd_purchase_target_handoff',[actor.companyId,target.id]];
 const row=await nativeProjectReadFirst<Record<string,string|number|null>>(kind,values,database,{companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,role:actor.role});
 if(row&&row.project_id!==projectId)throw new ApiError(409,'PROJECT_SOURCE_CHANGED','The original Project source changed.');
 return row;
}
async function source(database:SqlDatabase,actor:StaffActor,id:string,member:boolean){
 const row=await nativeProjectReadFirst<Source>('projects_rd_purchase_source',[id,actor.companyId,member,actor.userId,actor.userId],database,{companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,role:actor.role});
 if(!row)throw new ApiError(404,"PROJECT_NOT_FOUND","Project not found in the current workspace.");
 return row;
}
async function current(database:SqlDatabase,actor:StaffActor,key:string,permission:string){
 if(!hasPermission(actor,permission))throw new ApiError(403,"PROJECT_ACCESS_CHANGED","Choose a current Project assignment.");
 // Explicit Project membership can cross a staff branch. Preserve that owner
 // policy while validating the actual selected assignment, never another role.
 const scope={company_id:actor.companyId,branch_id:actor.branchId,department_id:actor.departmentId};
 const check=async(unit:SqlDatabase)=>{
  const found=await nativeProjectReadFirst<{allowed:boolean}>('projects_rd_purchase_assignment_authority',[actor.assignmentId,actor.userId,actor.role,permission,scope.company_id,scope.branch_id,scope.department_id],unit,{companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,role:actor.role});
  if(!found?.allowed)throw new ApiError(403,"PROJECT_ACCESS_CHANGED","Choose a current Project assignment.");
  const guards=[...workContextGuards(unit,actor,key),...iamMutationGuards(unit,actor,key)];
  for(const guard of guards){
   if(isNativeWorkflowWrite(guard))await guard.withContext({db:unit,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,key,now:Date.now()}).run();
   else await guard.run();
  }
  await clearWorkflowCommandAssertions(unit,key).run();
 };
 if(units.get(database)?.companyId===actor.companyId)return check(database);
 if(!isTransactionalSqlDatabase(database))throw new ApiError(503,"PROJECT_TRANSACTION_REQUIRED","Project authority requires its current Holding transaction.");
 await database.transaction(check);
}
export async function projectPurchaseControls(database:SqlDatabase,actor:StaffActor,options?:{strictProduct:true}){
 const mode=options?.strictProduct?'enforced':await projectsPackageEnforcementMode();if(mode==="disabled")return undefined;
 await current(database,actor,`project-read:${randomUUID()}`,"records.read");
 const capabilities=["projects.wbs","projects.tasks","projects.time","projects.handover","projects.costs"];
 const all=await readPurchasedAccesses(database,mode,actor.companyId,capabilities);
 return Object.fromEntries(capabilities.map(code=>[code,{newWork:all[code].newWork,settleExisting:all[code].settleExisting,history:all[code].history,revision:all[code].revision}]));
}
export async function requireProjectPurchasedRead(database:SqlDatabase,actor:StaffActor,id?:string,capability:ProjectCapability="projects.wbs",member=true){
 const access=await projectPurchaseControls(database,actor);if(!access)return;
 if(!access[capability].history)throw new ApiError(403,"PACKAGE_REQUIRED","This Project work requires its purchased capability or retained history.");
 if(id)await source(database,actor,id,member);
 return access[capability];
}

type OwnerUnit={companyId:string;checks:Array<()=>Promise<void>>};
const units=new WeakMap<SqlDatabase,OwnerUnit>();
/** Private named composition for Projects and its actual Operations task port.
 * It cannot register an arbitrary supplied client, and all final checks follow
 * the complete caller effect set rather than an inner command receipt. */
export async function inProjectOwnerUnit<Result>(owner:SqlDatabase,companyId:string,run:(database:SqlDatabase)=>Promise<Result>,sourceLocks?:(database:SqlDatabase)=>Promise<void>){
 const registered=units.get(owner);if(registered){if(registered.companyId!==companyId||sourceLocks)throw new ApiError(503,"PROJECT_TRANSACTION_REQUIRED","A fresh same-Company owned task transaction is required for source locks.");return run(owner);}
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"PROJECT_TRANSACTION_REQUIRED","Projects requires its complete owned Holding transaction.");
 try{return await owner.transaction(async database=>{
  const unit:OwnerUnit={companyId,checks:[]};units.set(database,unit);
  try{if(sourceLocks)await sourceLocks(database);await database.batch(companyPurchaseReadLocks(database,companyId));const result=await run(database);await flushFinanceDeferredEffects(database);for(const check of unit.checks)await check();return result;}
  finally{units.delete(database);}
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
export function deferProjectOwnerCheck(database:SqlDatabase,companyId:string,check:()=>Promise<void>){
 const unit=units.get(database);if(!unit||unit.companyId!==companyId)throw new ApiError(503,'PROJECT_TRANSACTION_REQUIRED','The complete Project transaction is required.');unit.checks.push(check);
}
async function standaloneProjectSourceReadLocks(database:SqlDatabase,companyId:string){
 await database.batch([companyPurchaseReadLocks(database,companyId)[0],projectTaskSourceReadLocks(database),await nativeProjectLock('projects_lock_project_members_share_exclusive',[],database),...projectWorkerReferenceSourceReadLocks(database)]);
 await lockQueuedCommandAuthority(database);
}
async function workerReferences(database:SqlDatabase,companyId:string,users:readonly string[]){
 const staff:Array<{user:string;rows:StaffPerson[]}>=[];for(const user of users){const now=Date.now();staff.push({user,rows:(await StaffPolicyIdentityAccessFacts(database).readReadActiveStaffResults(companyId,now,now,user)).results});}
 return JSON.stringify({people:await projectWorkerReferenceWitness(database,companyId,users),staff});
}
async function memberUsers(database:SqlDatabase,id:string){return (await projectMemberRows(database,id)).results.map(row=>row.user_id);}
export function readReceiptOperation(database:SqlDatabase,actor:StaffActor,key:string){
 return nativeProjectReadFirst<{operation:string}>('projects_rd_command_receipt_operation',[key,actor.userId,actor.companyId],database,{companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,role:actor.role});
}
export async function withProjectPurchasedCommand<Result>(owner:SqlDatabase,actor:StaffActor,
 command:{key:string;operations:readonly string[];projectId:string;purpose:CapabilityPurpose;capability?:ProjectCapability;permission?:string;existing?:boolean;member?:boolean;target?:ProjectPurchaseTarget;memberUserIds?:readonly string[]},run:(database:SqlDatabase)=>Promise<Result>){
 const mode=await projectsPackageEnforcementMode();if(mode==="disabled")return run(owner);
 const members=command.memberUserIds?[...new Set(command.memberUserIds)].sort():null,workers=members?[...new Set([actor.userId,...members])].sort():null,context=JSON.stringify(actor);
 const execute=async(database:SqlDatabase)=>{
  const prior=await readReceiptOperation(database,actor,command.key);
  const replay=!!prior&&command.operations.includes(prior.operation),purpose=replay?"history" as const:command.purpose;
  const before=command.existing||replay?await source(database,actor,command.projectId,command.member!==false):undefined;
  const childBefore=command.target?await targetImage(database,actor,command.projectId,command.target):null;
  const capability=command.capability??"projects.wbs",key=`project-purchase:${randomUUID()}`,permission=command.permission??"records.write";
  const scopes=[...new Set<ProjectCapability>(["projects.wbs",capability])].map(code=>({companyId:actor.companyId,capability:code,purpose}));
  const boundaries=await Promise.all(scopes.map(async(scope,index)=>({key:`${key}:${index}`,boundary:(await primePurchaseBoundary(database,mode,`${key}:${index}`,scope))!})));
  for(const scope of scopes)await checkPurchasedCapability(database,mode,scope);
  await current(database,actor,key,permission);await runPurchaseBoundary(database,boundaries.flatMap(item=>item.boundary.before));
  const workerImage=workers?await workerReferences(database,actor.companyId,workers):null,
   expectedMembers=members?(replay?await memberUsers(database,command.projectId):members):null;
  deferProjectOwnerCheck(database,actor.companyId,async()=>{
   if(workers&&(JSON.stringify(actor)!==context||workerImage!==await workerReferences(database,actor.companyId,workers)||JSON.stringify(expectedMembers)!==JSON.stringify(await memberUsers(database,command.projectId))))throw new ApiError(409,'PROJECT_WORKER_REFERENCE_CHANGED','The original worker reference or prepared Project membership changed during the command.');
   const after=await source(database,actor,command.projectId,command.member!==false);
   if(before&&Object.keys(before).some(field=>before[field as keyof Source]!==after[field as keyof Source]))throw new ApiError(409,"PROJECT_SOURCE_CHANGED","The original Project owner or workspace changed.");
   if(command.target){const childAfter=await targetImage(database,actor,command.projectId,command.target);if(!childAfter||childBefore&&JSON.stringify(childBefore)!==JSON.stringify(childAfter))throw new ApiError(409,'PROJECT_SOURCE_CHANGED','The original Project source changed.');}
   await current(database,actor,key,permission);
   const observations=await runPurchaseBoundary(database,boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database, item.key)]));
   boundaries[0]?.boundary.observe?.(observations);
  });
  return run(database);
 };
 if(units.get(owner)?.companyId===actor.companyId){if(members)throw new ApiError(503,'PROJECT_TRANSACTION_REQUIRED','Project membership requires its complete fresh worker-source unit.');return execute(owner);}
 return inProjectOwnerUnit(owner,actor.companyId,execute,database=>standaloneProjectSourceReadLocks(database,actor.companyId));
}
