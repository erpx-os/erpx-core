import 'server-only';
import {createHash} from 'node:crypto';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {personImage,type Lane9Actor} from './native-lane-9/client';
import {projectActiveSources, projectEngagements, projectPeople} from './pp-read-tail-r69-native';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {projectWorkerStartupSubject,projectWorkerStartupRetainedSubject} from '@erpx/identity-access-server/public/project-worker-startup-subject';
import {projectWorkerOrganizationSource} from '@erpx/organization-server/public/project-worker-startup-sources';
import {type WorkerStartupConsumer} from '@erpx/people-payroll-server/adapters/project-worker-startup-source-sql';
import type {ProjectWorkerSelection} from '@erpx/people-payroll-server/domain/project-worker-startup';
export const parseJson=<T>(value:unknown):T=>typeof value==='string'?JSON.parse(value) as T:value as T;
export async function projectWorkerPersonUser(database:SqlDatabase,personId:string,companyId:string){return (await nativePeoplePayrollReadAll<{user_id:string|null}>('people_payroll_rd_project_worker_person_user',[personId,companyId],database)).results[0]??null;}
export async function projectWorkerState(database:SqlDatabase,actor:WorkContext,selection:ProjectWorkerSelection,consumer:WorkerStartupConsumer='projects'){
 let personId='personId' in selection?selection.personId:undefined,accountId='accountId' in selection?selection.accountId:undefined;
 if(personId&&!accountId){const person=await projectWorkerPersonUser(database,personId,actor.companyId);const retained=(await nativePeoplePayrollReadAll<{account_id:string}>(consumer==='learn'?'people_payroll_rd_project_worker_account_learn':'people_payroll_rd_project_worker_account_projects',[personId,actor.companyId],database)).results[0];accountId=retained?.account_id??person?.user_id??undefined;}
 const retainedSelection='personId'in selection&&!('accountId'in selection);const account=accountId?await (retainedSelection?projectWorkerStartupRetainedSubject:projectWorkerStartupSubject)(database,actor.companyId,accountId):null;
 const people=account?(await projectPeople<Record<string,unknown>>(database, actor.companyId, account.id, account.email, personId??'')).results:personId?(await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_project_worker_person',[actor.companyId,personId],database)).results:[];
 if(!personId&&account){const linked=people.filter(row=>row.user_id===account.id||account.personIds.includes(String(row.id)));if(linked.length===1)personId=String(linked[0].id);}
 const person=people.find(row=>row.id===personId)??null;
 const engagements=person?(await projectEngagements<Record<string,unknown>>(database, actor.companyId, String(person.id))).results:[];
 const engagement=engagements.length===1?engagements[0]:null;
 const [organization,managers,starter,placements,marked]=await Promise.all([
  projectWorkerOrganizationSource(database,actor.companyId),
  projectActiveSources<{id:string;name:string;person_source:string;engagement_source:string}>(database, actor.companyId),
  person?nativePeoplePayrollReadAll<{command_id:string;request_hash:string;engagement_id:string;account_id:string;proof:unknown}>(consumer==='learn'?'people_payroll_rd_project_worker_starter_learn':'people_payroll_rd_project_worker_starter_projects',[actor.companyId,person.id],database):Promise.resolve({results:[]}),
  engagement?nativePeoplePayrollReadAll<Record<string,unknown>>(consumer==='learn'?'people_payroll_rd_project_worker_placements_learn':'people_payroll_rd_project_worker_placements_projects',[actor.companyId,engagement.id],database):Promise.resolve({results:[]}),
  person?nativePeoplePayrollReadAll<Record<string,unknown>>(consumer==='learn'?'people_payroll_rd_project_worker_marked_learn':'people_payroll_rd_project_worker_marked_projects',[person.id],database).then(result=>result.results[0]):null,
 ]);
 const source=starter.results.length===1?starter.results[0]:null;
 const image=person?await projectWorkerPersonImage(database,actor.companyId,String(person.id),actor):JSON.stringify(people);
 return {retainedSelection,account,person,people,engagement,engagements,organization,managers:managers.results,source,starterCount:starter.results.length,placements:placements.results,marked:!!marked,image};
}
/** Native lane 9: the Company-scoped statement, projection and response shape
 * are owned by the Rust axum/sqlx service; this adapter only transports the
 * bounded image and fails closed when the native runtime is unavailable. */
export async function projectWorkerPersonImage(database:SqlDatabase,companyId:string,personId:string,actor?:Lane9Actor){return personImage(database,companyId,personId,actor);}
export type ProjectWorkerState=Awaited<ReturnType<typeof projectWorkerState>>;
export function projectWorkerContext(actor:WorkContext,state:ProjectWorkerState,consumer:WorkerStartupConsumer='projects'){return createHash('sha256').update(JSON.stringify([...(consumer==='learn'?['learn']:[]),actor.holdingId,actor.companyId,actor.userId,actor.assignmentId,actor.role,actor.authority??null,actor.iam,state.account?.image,state.people,state.engagements,state.organization.image,state.managers,state.source,state.placements])).digest('hex');}
