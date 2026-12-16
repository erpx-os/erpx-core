import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {loadIamAuthority} from '@erpx/identity-access-server/adapters/iam-store';
import {runtimeEnv} from '../../../../../platform/runtime/server/src/public/runtime';
import { executeNativeAll, executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityControlRead,planIdentityStatement} from './native-control-read-plan';
/** Explicit already-authorized Company account only. A name/email never
 * chooses a Person, creates an account or grants Company membership. */
export async function projectWorkerStartupSubject(database:SqlDatabase,companyId:string,accountId:string){
 const membersPlan=await planIdentityControlRead('pc_worker_startup_members',[companyId,accountId]);
 const members=(await executeNativeAll<Record<string,unknown>>(database, membersPlan)).results;
 if(!members.length)return null;
 const control=(await runtimeEnv()).CONTROL_DB,account=await executeNativeFirst<{id:string;name:string;email:string;updatedAt:unknown}>(control, await planIdentityControlRead('pc_user_extended_name_email',[accountId]));if(!account)return null;
 const linkagePlan=await planIdentityControlRead('pc_worker_startup_linkage',[companyId,accountId]);
 const linkage=(await executeNativeAll(database, linkagePlan)).results;
 return {active:true,personIds:linkage.flatMap(row=>typeof row.person_id==='string'?[row.person_id]:[]),id:account.id,name:account.name,email:account.email,image:JSON.stringify({account,members,linkage})};
}

/** Exact current Company membership options; search never infers a Person. */
export async function projectWorkerStartupAccountOptions(database:SqlDatabase,companyId:string,query:string){
 const subjects=(await executeNativeAll<{user_id:string}>(database, await planIdentityControlRead('pc_worker_startup_subjects', [companyId]))).results;
 if(!subjects.length)return [];
 const control=(await runtimeEnv()).CONTROL_DB;
 const rows=(await executeNativeAll<{id:string;name:string;email:string}>(control, await planIdentityControlRead('pc_worker_startup_subject_options', [subjects.map(row=>row.user_id).join(','), query, query]))).results;
 return rows;
}
/** Durable HR placement rechecks its saved real author, not an invented Work
 * context. Browser-context expiry is not job authorization; explicit session
 * revocation and original IAM/assignment revisions are retained. */
export async function projectWorkerStartupJobAuthority(database:SqlDatabase,companyId:string,actorId:string,saved:Record<string,unknown>){
 const iam=saved.iam&&typeof saved.iam==='object'?saved.iam as Record<string,unknown>:{};
 const row=await planIdentityStatement(database,'pc_worker_startup_job_authority',[saved.assignmentId,actorId,companyId,saved.role,iam.queuedAssignmentVersion??saved.assignmentVersion??null,saved.sessionId??null]).first<Record<string,unknown>>();
 if(!row)return null;
 const current=await loadIamAuthority(database,companyId,actorId,String(saved.role),typeof saved.sessionId==='string'?saved.sessionId:undefined);
 if(!current.permissions.includes('people.manage')||!current.permissions.includes('organization.manage'))return null;
 for(const field of ['identityVersion','roleRevision','hrAppointmentVersion','emergencyUntil'] as const)if(iam[field]!==undefined&&iam[field]!==current[field])return null;
 return JSON.stringify({row,current});
}

/** Source-bound history label, never a current membership authorization. */
export async function projectWorkerStartupRetainedSubject(database:SqlDatabase,companyId:string,accountId:string){
 const current=await projectWorkerStartupSubject(database,companyId,accountId);if(current)return current;
 const control=(await runtimeEnv()).CONTROL_DB,account=await executeNativeFirst<{id:string;name:string;email:string;updatedAt:unknown}>(control, await planIdentityControlRead('pc_user_extended_name_email',[accountId]));if(!account)return null;
 const retainedPlan=await planIdentityControlRead('pc_worker_startup_retained',[companyId,accountId]);
 const assignments=(await executeNativeAll(database, retainedPlan)).results;
 return {active:false,personIds:[] as string[],id:account.id,name:account.name,email:account.email,image:JSON.stringify({account,assignments})};
}
export async function projectWorkerAppliedEvidenceImage(database:SqlDatabase,companyId:string,caseId:string){const plan=await planIdentityControlRead('pc_worker_startup_evidence',[companyId,caseId]);return executeNativeFirst<string>(database, plan, 'image');}
