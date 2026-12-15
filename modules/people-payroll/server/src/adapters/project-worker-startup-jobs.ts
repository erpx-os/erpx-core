import 'server-only';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import { ppRd33FourColByIdCompany } from './pp-read-tail-r33-sources';
import {projectWorkerCommandEvidenceImage} from '@erpx/workflow-server/public/project-worker-startup-evidence';
import {randomUUID} from 'node:crypto';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {projectWorkerStartupJobAuthority,projectWorkerStartupSubject,projectWorkerAppliedEvidenceImage} from '@erpx/identity-access-server/public/project-worker-startup-subject';
import {projectWorkerOrganizationSource} from '@erpx/organization-server/public/project-worker-startup-sources';
import {checkPurchasedCapability,primePurchaseBoundary,runPurchaseBoundary} from '@erpx/commercial-server/public/purchase-boundary-client';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {workerStartupSourcePolicy,type WorkerStartupConsumer} from '@erpx/people-payroll-server/adapters/project-worker-startup-source-sql';
import {projectWorkerSourceChanged,projectWorkerSourceLocks} from '@erpx/people-payroll-server/adapters/project-worker-startup-unit';
import {projectWorkerPersonImage,parseJson,projectWorkerPersonUser} from '@erpx/people-payroll-server/adapters/project-worker-startup-state';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
/** Preflight selects a unit, never authorizes it. The exact case and native
 * proof are repeated under all leases; a unit never switches into fallback. */
export function projectWorkerJobPreflight(database:SqlDatabase,now:number){return nativePeoplePayrollReadAll<{id:string;company_id:string;consumer:WorkerStartupConsumer}>('people_payroll_rd_project_worker_job_preflight',[now,now],database).then(result=>result.results[0]);}
export function projectWorkerJobSourceLocks(database:SqlDatabase){return projectWorkerSourceLocks(database,true);}
export async function prepareProjectWorkerJob(database:SqlDatabase,target:{id:string;company_id:string;consumer:WorkerStartupConsumer}){
 const policy=workerStartupSourcePolicy(target.consumer),projectWorkerCapabilities=policy.capabilities,changed=()=>projectWorkerSourceChanged(target.consumer);
 const source=(await nativePeoplePayrollReadAll<{id:string;company_id:string;person_id:string;engagement_id:string;account_id:string;version:number;status:string;created_by:string;actor_id:string;authorizing_assignment_id:string;authority_json:string;definition:unknown;review_snapshot:unknown;effective_at:number;proof:unknown}>('people_payroll_rd_project_worker_job_source',[target.id,target.company_id,target.consumer],database)).results[0];
 if(!source||source.status!=='scheduled')throw changed();
 const saved=parseJson<Record<string,unknown>>(source.authority_json),definition=parseJson<Record<string,unknown>>(source.definition),beforeAccount=await projectWorkerStartupSubject(database,source.company_id,source.account_id),beforeAuthority=await projectWorkerStartupJobAuthority(database,source.company_id,source.actor_id,saved),beforeOrg=await projectWorkerOrganizationSource(database,source.company_id),beforeEngagement=(await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_project_worker_engagement',[source.engagement_id,source.person_id,source.company_id],database)).results[0]??null;
 if(!beforeAccount||!beforeAuthority||!beforeEngagement||saved.assignmentId!==source.authorizing_assignment_id||source.created_by!==source.actor_id)throw changed();
 const managerImage=typeof definition.managerPersonId==='string'?await projectWorkerPersonImage(database,source.company_id,definition.managerPersonId):null;
 const person=await projectWorkerPersonUser(database,source.person_id,source.company_id);if(person?.user_id!==source.account_id)throw changed();
 for(const feature of policy.releases)await assertProductionModuleEnabled(database,source.company_id,feature);
 for(const capability of projectWorkerCapabilities)await checkPurchasedCapability(database,'enforced',{companyId:source.company_id,capability,purpose:'settle-existing'});
 const key=`project-worker-job:${randomUUID()}`,boundaries=await Promise.all(projectWorkerCapabilities.map(async (capability,index)=>({key:`${key}:${index}`,boundary:(await primePurchaseBoundary(database,'enforced',`${key}:${index}`,{companyId:source.company_id,capability,purpose:'settle-existing'}))!})));await runPurchaseBoundary(database, boundaries.flatMap(item=>item.boundary.before));
 return {async finish(){
  const after=(await nativePeoplePayrollReadAll<{status:string;version:number;definition:unknown;review_snapshot:unknown}>('people_payroll_rd_project_worker_job_status',[source.id,source.company_id],database)).results[0],engagement=(await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_project_worker_engagement',[source.engagement_id,source.person_id,source.company_id],database)).results[0]??null,position=beforeOrg.positions.find(row=>row.id===definition.positionId);
  if(!after||after.status!=='completed'||Number(after.version)!==Number(source.version)+1||!engagement||engagement.status!=='active'||Number(engagement.version)!==Number(beforeEngagement.version)+1||!position||engagement.position_id!==position.id||engagement.level_id!==position.level_id||engagement.manager_person_id!==(definition.managerPersonId??null))throw changed();
  const expected=await projectWorkerPersonImage(database,source.company_id,source.person_id),expectedEvidence=await projectWorkerCommandEvidenceImage(database,source.company_id,source.id),expectedApplied=await projectWorkerAppliedEvidenceImage(database,source.company_id,source.id);
  await runPurchaseBoundary(database, boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database, item.key)]));await flushFinanceDeferredEffects(database);
  const [account,authority,organization,image,retained]=await Promise.all([projectWorkerStartupSubject(database,source.company_id,source.account_id),projectWorkerStartupJobAuthority(database,source.company_id,source.actor_id,saved),projectWorkerOrganizationSource(database,source.company_id),projectWorkerPersonImage(database,source.company_id,source.person_id),nativePeoplePayrollReadAll<Record<string,unknown>>(target.consumer==='learn'?'people_payroll_rd_project_worker_retained_learn':'people_payroll_rd_project_worker_retained_projects',[source.id,source.company_id,(parseJson<{commandId:string}>(source.proof)).commandId],database).then(result=>result.results[0])]);
  const managerAfter=typeof definition.managerPersonId==='string'?await projectWorkerPersonImage(database,source.company_id,definition.managerPersonId):null;
  const terminal=(await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_project_worker_terminal',[source.id,source.company_id],database)).results[0];
  if(!terminal||expectedEvidence!==await projectWorkerCommandEvidenceImage(database,source.company_id,source.id)||expectedApplied!==await projectWorkerAppliedEvidenceImage(database,source.company_id,source.id)||managerImage!==managerAfter||beforeAccount.image!==account?.image||beforeAuthority!==authority||beforeOrg.image!==organization.image||expected!==image||!retained)throw changed();
  for(const feature of policy.releases)await assertProductionModuleEnabled(database,source.company_id,feature);
  for(const capability of projectWorkerCapabilities)await checkPurchasedCapability(database,'enforced',{companyId:source.company_id,capability,purpose:'settle-existing'});
 }};
}
