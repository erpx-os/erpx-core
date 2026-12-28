import {afterEach,beforeEach,describe,expect,it,test,vi} from 'vitest';
import {createElement,isValidElement,type ComponentProps,type ReactElement,type ReactNode} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {ProjectPurchaseProvider,useProjectPurchases} from '@erpx/projects-ui/components/purchase-context';
import {createProjectCommandFetch,projectFormUnchanged} from '@erpx/projects-ui/lib/project-command';
import type {ProjectPurchaseControls} from '@erpx/projects-ui/lib/purchase-controls';
import {ProjectEditor} from '@erpx/work-projection-ui/components/staff-work-controls';
vi.mock('next/navigation',()=>({useRouter:()=>({push:vi.fn(),replace:vi.fn(),refresh:vi.fn()}),usePathname:()=>'/holdings/holding/projects/project',useSearchParams:()=>new URLSearchParams(),forbidden:()=>{throw Error('Forbidden page');},notFound:()=>{throw Error('Page not found');},redirect:()=>{throw Error('Redirect page');},unstable_rethrow:()=>{}}));
afterEach(()=>vi.unstubAllGlobals());
test('keeps the Projects purchase provider DOM-free for specialized descendants while passing only its original owner controls',()=>{
 const child=createElement('section',{className:'retained-specialized-project'},createElement('form',{className:'retained-project-form'},createElement('input',{name:'projectDraft',defaultValue:'Retained project draft'}))),expected=renderToStaticMarkup(child);
 for(const purchases of [undefined,projectControls(),projectControls(false,true),projectControls(false,false)]){let received:ProjectPurchaseControls|undefined;function Child(){received=useProjectPurchases();return child;}const props={purchases,children:createElement(Child)},html=renderToStaticMarkup(createElement(ProjectPurchaseProvider,props));expect(html).toBe(expected);expect(received).toBe(purchases);expect(html).not.toContain('public-project-observation');expect(html).not.toContain('company_package_grants');}
});
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {StaffActor,StaffPerson} from "@erpx/operations-server/public/staff-policy";
import {projectSchema,type ProjectRow} from "@erpx/projects-server/domain/staff-projects";
import {createStaffProjectsApplication,type StaffProjectsRepository} from "@erpx/projects-server/application/staff-projects";
import {projectMilestoneSchema,type ProjectMilestoneRow} from "@erpx/projects-server/domain/milestones";
type StaffProjectsPorts<Effect> = Parameters<typeof createStaffProjectsApplication<Effect>>[0];
const actor:WorkContext={userId:'owner',name:'Owner',email:'owner@example.test',assignmentId:'assignment',role:'holding_owner',companyId:'company',branchId:null,departmentId:null,holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',scope:{kind:'holding',holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',companyId:'company'},assignmentScope:'holding',inherited:false,modules:['projects','finance'],assignments:[],workspaces:[]};
const project:ProjectRow={id:'project',company_id:'company',branch_id:'branch',department_id:'department',title:'Owned implementation',description:'Approved work',owner_user_id:'owner',lifecycle_status:'active',version:4,updated_at:1};
const staff:StaffPerson={company_id:'company',branch_id:'branch',department_id:'department',person_id:'person',user_id:'owner',legal_name:'Owner',engagement_id:'engagement',engagement_version:2,worker_type:'employee',start_date:'2026-01-01',end_date:null,manager_person_id:null,level_id:null,level_name:null,level_rank:null};
function repository<R extends object>(facts:Partial<R>,calls:string[]):R{return new Proxy(facts,{get(target,key){if(key==='then')return undefined;if(key in target)return target[key as keyof R];if(typeof key==='string'&&/^(prepare|guard|lock)/.test(key))return (...args:unknown[])=>{calls.push(key+':'+JSON.stringify(args));return key;};return ()=>{throw Error('Unexpected fact '+String(key));};}})as R;}
function commands(calls:string[]){return {async replay<Result=Record<string,unknown>>():Promise<Result|null>{calls.push('replay');return null;},async commit<Result>(_actor:StaffActor,_key:string,op:string,_input:unknown,_id:string,_version:number,result:Result,effects:string[],scope?:Pick<StaffActor,'companyId'|'branchId'|'departmentId'>){calls.push('commit:'+op+':'+effects.join(',')+':'+JSON.stringify(scope));return result;}};}
function common(calls:string[]){return {clock:{now:()=>Date.parse('2026-10-06T00:00:00Z')},commands:commands(calls),getProject:async()=>({...project}),activeStaff:async(_company:string,userId:string)=>{calls.push('staff:'+userId);return {...staff,user_id:userId};},staffGuard:(_key:string,_company:string,userId:string,suffix?:string)=>'staff:'+userId+':'+(suffix??''),requirePermission:(a:WorkContext,p:string)=>{calls.push(p);return a;}};}
function brief(facts:Partial<StaffProjectsRepository<string>>={}){const calls:string[]=[],ports:StaffProjectsPorts<string>={...common(calls),repository:repository<StaffProjectsRepository<string>>({visibleProject:async()=>({...project}),...facts},calls)};return {calls,ports,app:createStaffProjectsApplication(ports)};}
const milestone:ProjectMilestoneRow={id:'milestone',company_id:'company',project_id:'project',parent_milestone_id:null,ordinal_position:0,title:'Delivery',description:'',due_at:1,owner_user_id:'member',owner_name:'Member',state:'planned',version:1,created_by:'owner',completed_at:null,created_at:1,updated_at:1,depends_on_ids:[],depends_on_titles:[],blocked_by_titles:[],blocked_by_count:0};
const milestoneInput=projectMilestoneSchema.parse({title:'Delivery',dueAt:'2026-10-08T12:00:00Z',ownerUserId:'member'});
const time={id:'time',project_id:'project',user_id:'member',work_date:'2026-10-05',minutes:30,state:'submitted' as const,version:1,reviewed_by:null,rejection_reason:'',created_at:1,updated_at:1,is_actor:false,can_review:true};
describe('Project brief and member ownership',()=>{
     test('missing current visible project keeps the existing 404 behavior',async()=>{const f=brief({visibleProject:async()=>null});await expect(f.app.getProject(actor,'missing')).rejects.toMatchObject({status:404,code:'PROJECT_NOT_FOUND'});});
});
describe('Milestone dependency and lifecycle decisions',()=>{
 test('durable graph constraint becomes a lifecycle error with the exact original cause',async()=>{const {readFileSync}=await import('node:fs');const {resolve}=await import('node:path');const root=resolve(__dirname,'../../../modules/projects/server/src');expect(()=>readFileSync(resolve(root,'application','milestones.ts'),'utf8')).toThrow();const rs=readFileSync(resolve(root,'adapters','project_commands.rs'),'utf8');expect(rs).toContain('"23514"');expect(rs).toContain('"PROJECT_EXECUTION_GRAPH_CYCLE" => Some(BusinessError::new(');expect(rs).toContain('FailureKind::Conflict');});
});
describe('Project graph reads',()=>{
 test('TS graph application is retired in favor of the native graph read',async()=>{const {readFileSync}=await import('node:fs');const {resolve}=await import('node:path');const root=resolve(__dirname,'../../../modules/projects/server/src');expect(()=>readFileSync(resolve(root,'application','graph.ts'),'utf8')).toThrow();expect(readFileSync(resolve(root,'application','structure.ts'),'utf8')).not.toContain('createProjectGraphApplication');expect(readFileSync(resolve(root,'domain','graph.ts'),'utf8')).not.toContain('buildProjectGraph');expect(readFileSync(resolve(root,'adapters','native-project-graph.ts'),'utf8')).toContain('nativeProjectGraph');});
});


function projectControls(newWork=true,settleExisting=true,costs=true):ProjectPurchaseControls{const access={newWork,settleExisting,history:true,revision:'public-project-observation'};return {'projects.wbs':access,'projects.tasks':access,'projects.time':access,'projects.handover':access,'projects.costs':costs?access:{newWork:false,settleExisting:false,history:false,revision:'public-project-observation'}};}
function projectHtml(node:React.ReactNode,purchases?:ProjectPurchaseControls){const props={purchases,children:node};return renderToStaticMarkup(createElement(ProjectPurchaseProvider,props));}
describe('Project command recovery and draft acknowledgements',()=>{
 test('transport failure and package denial retry the exact receipt, while an amended request receives a new key',async()=>{
  const requests:{key:string|null;body:unknown}[]=[],responses:(Response|Error)[]=[new Error('Connection ended'),Response.json({error:{message:'Package draining'}},{status:403}),Response.json({data:{id:'project',version:5}}),Response.json({data:{id:'project',version:6}})];let key=0;
  const fetcher=vi.fn(async(_url:RequestInfo|URL,init?:RequestInit)=>{requests.push({key:new Headers(init?.headers).get('Idempotency-Key'),body:init?.body});const response=responses.shift()!;if(response instanceof Error)throw response;return response;});const send=createProjectCommandFetch(fetcher,()=>`project-command-${++key}`);
  await expect(send('/api/v1/holdings/holding/projects/project',{title:'Reviewed draft',expectedVersion:4})).rejects.toThrow('Connection ended');await expect(send('/api/v1/holdings/holding/projects/project',{title:'Reviewed draft',expectedVersion:4})).rejects.toThrow('Package draining');expect(await send('/api/v1/holdings/holding/projects/project',{title:'Reviewed draft',expectedVersion:4})).toMatchObject({id:'project',version:5});await send('/api/v1/holdings/holding/projects/project',{title:'Newer edited draft',expectedVersion:5});expect(requests.slice(0,3).map(request=>request.key)).toEqual(['project-command-1','project-command-1','project-command-1']);expect(requests[3].key).toBe('project-command-2');expect(requests[0].body).toBe(requests[2].body);
 });
 test('an incomplete success never acknowledges or replaces the pending receipt',async()=>{
  const keys:string[]=[],responses=[Response.json({data:{id:'project'}}),Response.json({data:{id:'project',version:1}})];let key=0;const send=createProjectCommandFetch(async(_url,init)=>{keys.push(new Headers(init?.headers).get('Idempotency-Key')!);return responses.shift()!;},()=>`complete-${++key}`);await expect(send('/projects',{title:'Retain source identity'})).rejects.toThrow('acknowledgement is incomplete');expect(await send('/projects',{title:'Retain source identity'})).toEqual({id:'project',version:1});expect(keys).toEqual(['complete-1','complete-1']);
 });
 test('an earlier acknowledgement cannot clear a newer form edit version',()=>{let version='submitted';const form={getAttribute:()=>version} as unknown as HTMLFormElement,completion={form,formEditVersion:version};expect(projectFormUnchanged(completion)).toBe(true);version='newer';expect(projectFormUnchanged(completion)).toBe(false);});
});


import {projectTaskSourceEntry} from '@erpx/projects-server/public/rules/product-entry';
describe('Included Project task entry parser',()=>{
 test('accepts only canonical existing Task overview paths',()=>{expect(projectTaskSourceEntry('projects-routines/tasks/actual-task')).toEqual({kind:'task',id:'actual-task'});expect(projectTaskSourceEntry('projects-routines/tasks/actual-task/overview')).toEqual({kind:'task',id:'actual-task'});});
 test('rejects collections, creation, unrelated Work and malformed or query-labelled sources',()=>{for(const path of ['projects-routines/tasks','projects-routines/tasks/new','projects-routines/tasks/../overview','projects-routines/tasks/actual-task/history','work/actions','projects-routines/tasks/actual-task?projectId=claimed','projects-routines/tasks/actual-task#claimed','projects-routines/tasks/bad\\id','projects-routines/tasks/actual-task/overview/extra'])expect(projectTaskSourceEntry(path)).toBeNull();});
});

import {TaskEditor} from '@erpx/work-projection-ui/components/staff-work-controls';
describe('Project-native Task form',()=>{
 test('pins the actual source Project and omits standalone and routine creation without changing the task owner form',()=>{const html=projectHtml(createElement(TaskEditor,{base:'/holdings/holding',options:{people:[staff],levels:[],departments:[]},projects:[{id:'project',title:'Actual source Project'}],userId:'owner',fixedProjectId:'project'}),projectControls());expect(html).toContain('Actual source Project');expect(html).toContain('name="projectId"');expect(html).not.toContain('Standalone work');expect(html).not.toContain('Reusable routine template');expect(html).toContain('Create task');expect(html).toContain('Accountable assignee');});
 test('keeps the original standalone/routine choices on the normal Task creator',()=>{const html=projectHtml(createElement(TaskEditor,{base:'/holdings/holding',options:{people:[staff],levels:[],departments:[]},projects:[],userId:'owner'}));expect(html).toContain('Standalone work');expect(html).toContain('Reusable routine template');});
});

const memberPickerDisplay={people:[{user_id:'owner',legal_name:'Owner',department_id:'public-department',level_id:'public-level',level_name:'Engineer'}],levels:[{id:'public-level',name:'Engineer',rank:4}],departments:[{id:'public-department',display_name:'Engineering'}]};


// Project worker startup: real React SSR, original strict inputs, actual request
// handlers and native Response bodies through explicit request/UI ports.
import {createProjectWorkerCommands,type ProjectWorkerSource} from '@erpx/projects-ui/lib/worker-startup-command';
import {projectWorkerSelectionSchema,projectWorkerAccountsSchema,projectWorkerPrepareSchema,projectWorkerPlacementSchema,projectWorkerPlacementSubmitSchema,projectWorkerPlacementCancelSchema,type ProjectWorkerStartupView} from '@erpx/people-payroll-server/domain/project-worker-startup';
import {AccountPreferencesContext} from '@erpx/identity-access-ui/components/account-preferences-context';
import {setContextSwitching} from '@erpx/work-projection-ui/lib/context-switch';
import {ApiError,errorResponse} from '@erpx/platform-runtime-server/public/http';
const workerBase='/holdings/acme';
function workerView():ProjectWorkerStartupView{return {companyId:'company',available:true,schemaAvailable:true,contextKey:'a'.repeat(64),account:{id:'actual-company-account',name:'Actual Company member',email:'member@example.test'},person:null,engagement:null,placement:null,readiness:'person-required',canPrepare:true,canLink:false,canPreviewPlacement:false,canSubmitPlacement:false,canCancelPlacement:false,branches:[{id:'branch',name:'Actual Company Branch'}],departments:[{id:'department',branchId:'branch',name:'Actual Department'}],levels:[{id:'level',name:'Actual staff level'}],positions:[{id:'position',title:'Actual Project worker position',branchId:'branch',departmentId:'department',levelId:'level',isCeo:false}],managers:[{id:'manager',name:'Actual manager'}]};}
const workerAccounts={companyId:'company',accounts:[{id:'actual-company-account',name:'Actual Company member',email:'member@example.test'}]};
const workerFields={legalName:'Actual Worker',preferredName:'Worker',phone:'',countryCode:'TH',branchId:'branch',departmentId:'department',jobTitle:'Project worker',employmentType:'salaried',startDate:'2026-10-17',currency:'THB',managerPersonId:'manager',levelId:'level',reason:'Reviewed actual existing Company account'};
function workerSource(view=workerView()):ProjectWorkerSource{return {base:workerBase,companyId:view.companyId,accountId:view.account?.id??null,personId:view.person?.id??null,contextKey:view.contextKey,personVersion:view.person?.version??null,engagementVersion:view.engagement?.version??null,placementId:view.placement?.id??null,placementVersion:view.placement?.version??null};}
function savedWorker(id:string,seed=workerView()):ProjectWorkerStartupView{return {...seed,contextKey:'b'.repeat(64),person:{id,legalName:'Actual Worker',version:1},engagement:{id:'actual-engagement',version:1,status:'onboarding',branchId:'branch',departmentId:'department',positionId:null,levelId:'level',managerPersonId:'manager',startDate:'2026-10-17',currency:'THB',jobTitle:'Project worker'},readiness:'placement-required',canPrepare:false,canPreviewPlacement:true,canSubmitPlacement:true};}
function workerBrowser(){const node={isConnected:true,dataset:{workUser:'actual-hr',workRevision:'1',workCompany:'company',workAssignment:'actual-company-hr-org',workStale:'false'}},surface=Object.assign(new EventTarget(),{location:{origin:'https://projects.example.test'}}),events:CustomEvent[]=[];for(const name of ['erpx:record-command-saved','erpx:work-changed'])surface.addEventListener(name,event=>events.push(event as CustomEvent));vi.stubGlobal('window',surface);let current:typeof node|null=node;vi.stubGlobal('document',{documentElement:{dataset:{}},querySelector:(selector:string)=>selector==='[data-work-revision]'?current:null});setContextSwitching(false);return{node,events,remove(){current=null;},restore(){current=node;}};}
test('Project worker original cancellation receipt accepts no invented version and keeps its exact case/key through a malformed acknowledgement',async()=>{
 const b=workerBrowser(),seed=savedWorker('person');seed.placement={id:'actual-case',status:'scheduled',version:3,effectiveAt:Date.parse('2026-10-18T02:00Z')};seed.canCancelPlacement=true;const commands=createProjectWorkerCommands(()=>workerSource(seed)),keys:string[]=[];vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{if(init?.method!=='POST')return Response.json({data:{...seed,placement:{...seed.placement,status:'cancelled'}}});keys.push(new Headers(init.headers).get('Idempotency-Key')!);return Response.json({data:{id:keys.length===1?'other-case':'actual-case',status:'cancelled'}});});await expect(commands.submit({kind:'cancel',personId:'person',caseId:'actual-case',body:{expectedVersion:3}})).rejects.toThrow('acknowledgement is incomplete');expect(b.events).toEqual([]);const result=await commands.retry();expect(result.receipt).toEqual({id:'actual-case',status:'cancelled'});expect(result.acknowledge()).toBe(true);expect(new Set(keys).size).toBe(1);
});


type WorkerRouteContext={params:Promise<{holdingSlug:string;path?:string[]}>};
type WorkerRouteHandler=(request:Request,context:WorkerRouteContext)=>Promise<Response>;
const workerRouteContext=(path:string[]=[]):WorkerRouteContext=>({params:Promise.resolve({holdingSlug:'acme',path})});
function workerRequest(path:string[]=[],body?:unknown,query=''){return new Request(`https://projects.example.test/api/v1/holdings/acme/people/project-worker-startup${path.length?`/${path.join('/')}`:''}${query}`,{method:body===undefined?'GET':'POST',headers:body===undefined?{}:{'Content-Type':'application/json','Idempotency-Key':'route-key',Origin:'https://projects.example.test'},...(body===undefined?{}:{body:JSON.stringify(body)})});}
test('Project worker startup route retired: TS handlers absent and gateway pins live',async()=>{
 const {existsSync}=await import('node:fs'),{readFile}=await import('node:fs/promises');
 expect(existsSync(new URL("../../../modules/projects/ui/src/routes/api/v1/holdings/[holdingSlug]/people/project-worker-startup/[[...path]]/route.ts",import.meta.url))).toBe(false);
 expect(existsSync(new URL("../../../apps/projects/src/app/api/v1/holdings/[holdingSlug]/people/project-worker-startup/[[...path]]/route.ts",import.meta.url))).toBe(false);
 const pins=JSON.parse(await readFile(new URL("../../../scripts/local/native-api-paths.json",import.meta.url),'utf8')) as {holdingPaths:{method:string;path:string}[]},have=new Set(pins.holdingPaths.map(x=>x.method+' '+x.path));
 for(const p of ['GET people/project-worker-startup','POST people/project-worker-startup','GET people/project-worker-startup/accounts','POST people/project-worker-startup/prepare','GET people/project-worker-startup/people','POST people/project-worker-startup/{personId}/placement/preview','POST people/project-worker-startup/{personId}/placement/submit','POST people/project-worker-startup/{personId}/placements/{caseId}/cancel'])expect(have.has(p),p).toBe(true);
});
test('Project worker settings page retired; gateway and Dioxus screen own worker startup routing',async()=>{
 const {readFile}=await import('node:fs/promises');
 const [gateway,screens]=await Promise.all([new URL("../../../platform/composition/src/projects_page.rs",import.meta.url),new URL("../../../products/projects/ui/src/screens.rs",import.meta.url)].map(url=>readFile(url,'utf8')));
 expect(gateway).toContain('["settings", "workers"]');expect(gateway).toContain('"/holdings/{holding_slug}/projects-routines/{s1}/{s2}/{s3}"');
 expect(screens).toContain('pub fn worker_prepare_href');expect(screens).toContain('view.available && view.can_prepare');expect(screens).toContain('/settings/workers');
});





import {readProjectWorkerPeople,validProjectWorkerPeople} from '@erpx/projects-ui/lib/worker-startup-command';
import {projectWorkerPeopleSchema} from '@erpx/people-payroll-server/domain/project-worker-startup';
const unlinkedWorkerPeople={companyId:'company',people:[{id:'unlinked-native-person',legalName:'Actual unlinked employee',version:7,engagementId:'actual-native-engagement',engagementVersion:4}]};
test.each(['stale','removed'] as const)('Projects named employee picker original JSON after late %s refuses publication without events',async change=>{
 const b=workerBrowser(),current=workerSource(),calls:string[]=[];let started!:()=>void,release!:()=>void;const decoding=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;});class OriginalBody extends Response{override async json(){started();await pause;return super.json();}}vi.stubGlobal('fetch',async(url:RequestInfo|URL)=>{calls.push(String(url));return new OriginalBody(JSON.stringify({data:unlinkedWorkerPeople}));});const pending=readProjectWorkerPeople(()=>current,'Actual employee');await decoding;if(change==='stale')b.node.dataset.workStale='true';else b.remove();release();await expect(pending).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(calls).toEqual(['/api/v1/holdings/acme/people/project-worker-startup/people?query=Actual+employee']);expect(b.events).toEqual([]);expect(validProjectWorkerPeople(unlinkedWorkerPeople,'company')).toBe(true);expect(validProjectWorkerPeople(unlinkedWorkerPeople,'foreign-company')).toBe(false);expect(validProjectWorkerPeople({...unlinkedWorkerPeople,people:Array.from({length:51},()=>unlinkedWorkerPeople.people[0])},'company')).toBe(false);
});


test('Projects retained future cancel closes original uncertainty after target membership loss and keeps newer form/first completion',async()=>{
 const b=workerBrowser(),seed=savedWorker('retained-person');seed.placement={id:'retained-case',status:'scheduled',version:3,effectiveAt:Date.parse('2026-11-01T00:00Z')};seed.canCancelPlacement=true;let edit='original';const form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement,current=workerSource(seed),commands=createProjectWorkerCommands(()=>current),calls:{key:string;body:BodyInit|null|undefined}[]=[],reads:string[]=[],retained={...seed,placement:{...seed.placement,status:'cancelled',version:4},canCancelPlacement:false,canPreviewPlacement:false,canSubmitPlacement:false};
 vi.stubGlobal('fetch',async(url:RequestInfo|URL,init?:RequestInit)=>{if(init?.method==='POST'){calls.push({key:new Headers(init.headers).get('Idempotency-Key')!,body:init.body});if(calls.length===1)throw Error('Original cancellation response lost');return Response.json({data:{id:'retained-case',status:'cancelled'}});}reads.push(String(url));const selected=new URL(String(url),'https://projects.example.test');return Response.json({data:selected.searchParams.has('accountId')?{...seed,account:null,person:null,engagement:null,placement:null,contextKey:null,canCancelPlacement:false,canPreviewPlacement:false,canSubmitPlacement:false,readiness:'account-required'}:retained});});
 await expect(commands.submit({kind:'cancel',personId:'retained-person',caseId:'retained-case',body:{expectedVersion:3}},{form,formEditVersion:'original'})).rejects.toThrow('lost');edit='newer';const result=await commands.retry();expect(result.view.account?.id).toBe('actual-company-account');expect(result.unchanged()).toBe(false);expect(result.acknowledge()).toBe(true);expect(commands.pending()).toBe(false);expect(calls[1]).toEqual(calls[0]);expect(reads).toEqual(['/api/v1/holdings/acme/people/project-worker-startup?personId=retained-person']);expect(b.events[0].detail).toMatchObject({form,formEditVersion:'original'});
});
test('Projects retained history refresh still refuses a different Account for the captured worker and preserves the original request',async()=>{
 const b=workerBrowser(),seed=savedWorker('retained-person');seed.placement={id:'retained-case',status:'scheduled',version:1,effectiveAt:Date.parse('2026-11-01T00:00Z')};const commands=createProjectWorkerCommands(()=>workerSource(seed));vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>Response.json({data:init?.method==='POST'?{id:'retained-case',status:'cancelled'}:{...seed,account:{id:'foreign-account',name:'Other account',email:'other@example.test'}}}));await expect(commands.submit({kind:'cancel',personId:'retained-person',caseId:'retained-case',body:{expectedVersion:1}})).rejects.toThrow();expect(commands.pending()).toBe(true);expect(b.events).toEqual([]);
});



import * as wbsFoundation from '@erpx/platform-ui/components/foundation';
import {FormDisclosure as WbsDisclosure} from '@erpx/platform-ui/components/form-disclosure';
import {canonicalUiHref as wbsCanonical} from '@erpx/work-projection-ui/lib/destination-registry';
import {projectPurchased as wbsPurchased,projectStructurePurchased as wbsStructurePurchased} from '@erpx/projects-ui/lib/purchase-controls';
function wbsNodes(value:ReactNode,result:ReactElement<Record<string,unknown>>[]=[]):ReactElement<Record<string,unknown>>[]{
 if(Array.isArray(value)){for(const node of value)wbsNodes(node,result);return result;}if(isValidElement<Record<string,unknown>>(value)){result.push(value);wbsNodes(value.props.children as ReactNode,result);}return result;
}
import {Fragment as recordFragment} from 'react';
import {createProjectRecordCommands,type ProjectRecordCurrent,type ProjectRecordOwner} from '@erpx/projects-ui/lib/project-record-command';
import type {ProjectCostAllocationRow,ProjectCostSourceRow} from '@erpx/projects-server/public/rules/record-command-inputs';
const recordOwner:ProjectRecordOwner={companyId:'company',actorId:'owner',projectId:'project',version:4,lifecycleStatus:'active',isProjectOwner:true,canWriteCosts:true,canApproveCosts:true};
const recordCost:ProjectCostAllocationRow={id:'actual-cost',project_id:'project',journal_line_id:'actual-line',amount_minor:'100',amount:'1.00',state:'draft',version:3,created_by:'other-finance',approved_by:null,rejection_reason:'',created_at:1,updated_at:1,journal_id:'actual-journal',journal_number:'J-1',entry_date:'2026-10-05',currency:'THB',journal_status:'posted',account_code:'5000',account_name:'Expense',can_review:true,is_creator:false};
const recordCostSource:ProjectCostSourceRow={source_line_id:'actual-line',journal_id:'actual-journal',journal_number:'J-1',entry_date:'2026-10-05',currency:'THB',account_id:'expense',account_code:'5000',account_name:'Expense',description:'Original posted source',debit_minor:'10000',remaining_minor:'10000',debit:'100.00',remaining:'100.00'};
function recordSource(kind:ProjectRecordCurrent['kind']):ProjectRecordCurrent{
 const common={base:'/holdings/holding',projectId:'project',owner:recordOwner,purchases:projectControls(),draftVersion:1,dirty:false};
 if(kind==='milestones')return {...common,kind,milestones:[milestone],members:['member'],people:[{user_id:'owner',legal_name:'Owner'},{user_id:'member',legal_name:'Member'}],canManage:true};
 if(kind==='time')return {...common,kind,workLogs:[time],editable:true};
 return {...common,kind,costs:[recordCost],costSources:[recordCostSource],canReadCosts:true,canWriteCosts:true,canApproveCosts:true,editable:true};
}
function recordRequest(kind:ProjectRecordCurrent['kind']){return kind==='milestones'?{path:'projects/project/milestones',body:milestoneInput}:kind==='time'?{path:'projects/project/work-logs',body:{workDate:'2026-10-06',minutes:60}}:{path:'finance/project-cost-allocations',body:{projectId:'project',sourceLineId:'actual-line',amount:'1.00'}};}
function recordReply(kind:ProjectRecordCurrent['kind'],key:string){return {id:kind==='milestones'?`milestone-${key}`:kind==='time'?`project-time-${key}`:`project-cost-${key}`,version:1,...(kind==='milestones'?{}:{state:kind==='time'?'submitted':'draft'})};}
test.each(['milestones','time','costs'] as const)('closed %s ORIGINAL-JSON late source withholds ACK and retries exact first body/key under fresh native history',async kind=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let current=recordSource(kind),edit='first',started!:()=>void,release!:()=>void;const decoding=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;}),calls:{url:string;body:BodyInit|null|undefined;key:string;completion:unknown}[]=[],form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement;
 class OriginalJson extends Response{override async json(){started();await pause;return super.json();}}
 const commands=createProjectRecordCommands(async(url,init,completion)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!;calls.push({url:String(url),body:init?.body,key,completion});return calls.length===1?new OriginalJson(JSON.stringify({data:recordReply(kind,key)})):Response.json({data:recordReply(kind,key)});},()=>`original-${kind}`);commands.bind(()=>current);const request=recordRequest(kind),pending=commands.send(request.path,request.body,{form,formEditVersion:'first'});await decoding;edit='newer';browser.node.dataset.workRevision='2';release();await expect(pending).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(commands.hasPending()).toBe(true);expect(browser.events).toEqual([]);
 browser.node.dataset.workRevision='1';current={...current,owner:{...recordOwner,version:5,lifecycleStatus:'completed'},purchases:projectControls(false,false),draftVersion:2};const result=await commands.retry();expect(result.unchanged()).toBe(false);expect(calls[1]).toEqual(calls[0]);expect(result.acknowledge()).toBe(true);expect(result.acknowledge()).toBe(false);expect(browser.events).toEqual([]);
});
test.each(['milestones','time','costs'] as const)('closed %s refuses wrong native identity, first typed authority denial and body replacement while retaining original replay',async kind=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let current=recordSource(kind),count=0;const calls:{key:string;body:BodyInit|null|undefined}[]=[],commands=createProjectRecordCommands(async(_url,init)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!;calls.push({key,body:init?.body});return ++count===1?Response.json({error:{code:'WORK_ROLE_UNAVAILABLE',message:'Current native receipt authority unavailable'}},{status:403}):Response.json({data:{...recordReply(kind,key),...(count===2?{id:'foreign-native-record'}:{})}});},()=>`retained-${kind}`);commands.bind(()=>current);const request=recordRequest(kind);await expect(commands.send(request.path,request.body)).rejects.toThrow('authority');expect(commands.hasPending()).toBe(true);await expect(commands.send(request.path,{...request.body,reason:'Newer unsent fields'})).rejects.toThrow('Recover the original');expect(calls).toHaveLength(1);await expect(commands.retry()).rejects.toThrow('acknowledgement');expect(commands.hasPending()).toBe(true);
 current={...current,owner:{...recordOwner,actorId:'another-account'}};await expect(commands.retry()).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(calls).toHaveLength(2);current=recordSource(kind);expect((await commands.retry()).acknowledge()).toBe(true);expect(calls[2]).toEqual(calls[0]);
});
test('closed record transport validates actual rejected IDs and all independent transition/review receipt states',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';
 const cases:{source:ProjectRecordCurrent;path:string;body:unknown;receipt:{id:string;version:number;state?:string}}[]=[
  {source:recordSource('milestones'),path:'projects/project/milestones/milestone',body:{...milestoneInput,expectedVersion:1},receipt:{id:'milestone',version:2}},
  {source:recordSource('milestones'),path:'projects/project/milestones/milestone/transition',body:{action:'complete',expectedVersion:1,reason:'Independent actual milestone review'},receipt:{id:'milestone',version:2,state:'completed'}},
  {source:{...recordSource('time'),kind:'time',editable:true,workLogs:[{...time,id:'native-rejected-time',state:'rejected',is_actor:true,version:7}]},path:'projects/project/work-logs',body:{workDate:time.work_date,minutes:60,expectedVersion:7},receipt:{id:'native-rejected-time',version:8,state:'submitted'}},
  {source:recordSource('time'),path:'projects/project/work-logs/time/review',body:{action:'reject',expectedVersion:1,reason:'Independent time review'},receipt:{id:'time',version:2,state:'rejected'}},
  {source:{...recordSource('costs'),kind:'costs',costs:[{...recordCost,state:'rejected',is_creator:true}],costSources:[recordCostSource],canReadCosts:true,canWriteCosts:true,canApproveCosts:true,editable:true},path:'finance/project-cost-allocations',body:{projectId:'project',sourceLineId:'actual-line',amount:'1.00',expectedVersion:3},receipt:{id:'actual-cost',version:4,state:'draft'}},
  {source:recordSource('costs'),path:'finance/project-cost-allocations/actual-cost/review',body:{action:'approve',expectedVersion:3,reason:'Independent Finance review'},receipt:{id:'actual-cost',version:4,state:'approved'}},
 ];
 for(const scenario of cases){let call=0;const commands=createProjectRecordCommands(async()=>Response.json({data:++call===1?{...scenario.receipt,version:scenario.receipt.version+1}:scenario.receipt}));commands.bind(()=>scenario.source);await expect(commands.send(scenario.path,scenario.body)).rejects.toThrow('acknowledgement');expect((await commands.retry()).data).toEqual(scenario.receipt);}
});
test('closed owner schemas reject unknown fields/foreign paths without sending; independent time and Finance attempts never share keys',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';const send=vi.fn(async(_url:RequestInfo|URL,init?:RequestInit)=>{throw Error('Lost '+new Headers(init?.headers).get('Idempotency-Key'));}),timeCommands=createProjectRecordCommands(send,()=> 'time-key'),costCommands=createProjectRecordCommands(send,()=> 'cost-key');timeCommands.bind(()=>recordSource('time'));costCommands.bind(()=>recordSource('costs'));
 await expect(timeCommands.send('projects/foreign/work-logs',{workDate:'2026-10-06',minutes:60})).rejects.toThrow('Unsupported');await expect(timeCommands.send('projects/project/work-logs',{workDate:'2026-10-06',minutes:60,grant:true})).rejects.toThrow('Unsupported');expect(send).not.toHaveBeenCalled();for(const [kind,commands] of [['time',timeCommands],['costs',costCommands]] as const){const input=recordRequest(kind);await expect(commands.send(input.path,input.body)).rejects.toThrow('Lost');expect(commands.hasPending()).toBe(true);}expect(send.mock.calls.map(call=>new Headers(call[1]?.headers).get('Idempotency-Key'))).toEqual(['time-key','cost-key']);
});
test.each([false,true])('closed first known pre-effect time error permits correction only before uncertainty (earlier unknown %s)',async unknown=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let call=0,key=0;const current=recordSource('time'),commands=createProjectRecordCommands(async(_url,init)=>{call++;if(unknown&&call===1)throw Error('Lost original receipt');return call===(unknown?2:1)?Response.json({error:{code:'PROJECT_TIME_DAILY_LIMIT',message:'Correct the daily minutes'}},{status:422}):Response.json({data:recordReply('time',new Headers(init?.headers).get('Idempotency-Key')!)});},()=>`time-${++key}`);commands.bind(()=>current);const request=recordRequest('time');if(unknown)await expect(commands.send(request.path,request.body)).rejects.toThrow('Lost');await expect(unknown?commands.retry():commands.send(request.path,request.body)).rejects.toThrow('Correct');expect(commands.hasPending()).toBe(unknown);expect(browser.events).toEqual([]);if(unknown)expect((await commands.retry()).acknowledge()).toBe(true);else expect((await commands.send(request.path,{workDate:'2026-10-06',minutes:30})).acknowledge()).toBe(true);expect(key).toBe(unknown?1:2);
});
test('closed record ACK rechecks fresh owner after native decoding and missing SSR authority never sends',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let current=recordSource('milestones');const send=vi.fn(async(_url:RequestInfo|URL,init?:RequestInit)=>Response.json({data:recordReply('milestones',new Headers(init?.headers).get('Idempotency-Key')!)})),commands=createProjectRecordCommands(send);commands.bind(()=>current);const request=recordRequest('milestones'),result=await commands.send(request.path,request.body);current={...current,owner:{...recordOwner,version:5}};expect(()=>result.acknowledge()).toThrow('Project source');expect(commands.hasPending()).toBe(true);expect((await commands.retry()).acknowledge()).toBe(true);current={...current,owner:undefined};await expect(commands.send(request.path,request.body)).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(send).toHaveBeenCalledTimes(2);
});

// Final original generic Project callers now use fixed editor recovery. Ordinary
// standalone Staff commands retain their existing owner transport unchanged.
import {cloneElement as editorCloneElement} from 'react';
import {createProjectEditorCommands,type ProjectEditorCurrent,type ProjectEditorScope} from '@erpx/projects-ui/lib/project-editor-command';
const editorScope:ProjectEditorScope={companyId:'company',actorId:'owner',available:true,record:null};
function editorCurrent(kind:'project'|'task'):ProjectEditorCurrent{return {base:'/holdings/holding',kind,scope:editorScope,record:null,projects:[{id:'project',title:'Actual Project'}],options:{people:[{user_id:'owner',legal_name:'Owner'}],levels:[],departments:[]},members:[],purchases:projectControls(),draftVersion:1,dirty:false};}
const editorProjectBody={title:'Original Project',description:'Original brief',memberUserIds:['member'],expectedVersion:1};
const editorTaskBody={title:'Original task',description:'Original instructions',assigneeUserId:'owner',projectId:'project',startApprovers:[],completionApprovers:[],dueAt:null,expectedVersion:1,reason:''};
function editorNative(kind:'project'|'task'|'routine',key:string){return {id:`${kind==='project'?'project':kind==='task'?'task':'routine'}-${key}`,version:1,...(kind==='task'?{state:'ready'}:{})};}
test.each(['project','task'] as const)('closed %s editor retains first body/key through ORIGINAL JSON context loss and fresh native history without claiming changed-Work replay',async kind=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let current=editorCurrent(kind),edit='original',started!:()=>void,release!:()=>void;const decoding=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;}),form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement,calls:{url:string;body:BodyInit|null|undefined;key:string;completion:unknown}[]=[];
 class OriginalJson extends Response{override async json(){started();await pause;return super.json();}}
 const commands=createProjectEditorCommands(async(url,init,completion)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!;calls.push({url:String(url),body:init?.body,key,completion});return calls.length===1?new OriginalJson(JSON.stringify({data:editorNative(kind,key)})):Response.json({data:editorNative(kind,key)});},()=>`original-${kind}`);commands.bind(()=>current);const request=commands.send(kind==='project'?'projects':'staff-tasks',kind==='project'?editorProjectBody:editorTaskBody,{form,formEditVersion:'original'});await decoding;edit='newer';browser.node.dataset.workRevision='changed';release();await expect(request).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(commands.hasPending()).toBe(true);expect(browser.events).toEqual([]);
 browser.node.dataset.workRevision='1';current={...current,purchases:projectControls(false,false),draftVersion:2,scope:{...editorScope,available:false}};const result=await commands.retry();expect(result.unchanged()).toBe(false);expect(calls[1]).toEqual(calls[0]);expect(result.acknowledge()).toBe(true);expect(result.acknowledge()).toBe(false);expect(browser.events).toEqual([]);
});
test.each(['project','task'] as const)('closed %s editor retains first403/409 and a wrong native receipt instead of switching record/body',async kind=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let current=editorCurrent(kind),call=0;const calls:{body:BodyInit|null|undefined;key:string}[]=[],commands=createProjectEditorCommands(async(_url,init)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!;calls.push({body:init?.body,key});call++;return call===1?Response.json({error:{code:'WORK_ROLE_UNAVAILABLE',message:'Current receipt authority unavailable'}},{status:403}):call===2?Response.json({error:{code:'WORK_CONTEXT_CHANGED',message:'Current source context changed'}},{status:409}):Response.json({data:{...editorNative(kind,key),...(call===3?{id:'foreign-record'}:{})}});},()=> 'closed-editor');commands.bind(()=>current);const path=kind==='project'?'projects':'staff-tasks',body=kind==='project'?editorProjectBody:editorTaskBody;await expect(commands.send(path,body)).rejects.toThrow('authority');await expect(commands.send('routine-templates',{...body,title:'Newer unsent draft'})).rejects.toThrow('Recover the original');await expect(commands.retry()).rejects.toThrow('context');await expect(commands.retry()).rejects.toThrow('acknowledgement');expect(commands.hasPending()).toBe(true);
 current={...current,scope:{...editorScope,actorId:'another-account'}};await expect(commands.retry()).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(calls).toHaveLength(3);current=editorCurrent(kind);expect((await commands.retry()).acknowledge()).toBe(true);expect(calls[3]).toEqual(calls[0]);
});
test('closed editor binds actual Project/task/routine revisions and clone receipts, then refuses duplicate create after verified identity rebase',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';const projectRecord={kind:'project' as const,id:'actual-project',version:6,lifecycleStatus:'active'},taskRecord={kind:'task' as const,id:'actual-task',version:3,projectId:'project',state:'in_progress'},routineRecord={kind:'routine' as const,id:'actual-routine',version:5,projectId:'project'};
 const cases:{current:ProjectEditorCurrent;path:string;input:unknown;receipt:{id:string;version:number;state?:string}}[]=[
  {current:{...editorCurrent('project'),scope:{...editorScope,record:projectRecord},record:projectRecord},path:'projects/actual-project',input:{...editorProjectBody,expectedVersion:6},receipt:{id:'actual-project',version:7}},
  {current:{...editorCurrent('task'),scope:{...editorScope,record:taskRecord},record:taskRecord},path:'staff-tasks/actual-task/revise',input:{...editorTaskBody,expectedVersion:3,reason:'Reviewed native task revision'},receipt:{id:'actual-task',version:4,state:'ready'}},
  {current:{...editorCurrent('task'),scope:{...editorScope,record:routineRecord},record:routineRecord},path:'routine-templates/actual-routine',input:{...editorTaskBody,startApprovers:['reviewer'],published:true,expectedVersion:5},receipt:{id:'actual-routine',version:6}},
  {current:{...editorCurrent('task'),scope:{...editorScope,record:routineRecord},record:routineRecord},path:'routine-templates/actual-routine/clone',input:{...editorTaskBody,startApprovers:['reviewer'],published:true,expectedVersion:5},receipt:{id:'routine-native-key',version:1}},
 ];
 for(const scenario of cases){let call=0;const commands=createProjectEditorCommands(async()=>Response.json({data:++call===1?{...scenario.receipt,version:scenario.receipt.version+1}:scenario.receipt}),()=> 'native-key');commands.bind(()=>scenario.current);await expect(commands.send(scenario.path,scenario.input)).rejects.toThrow('acknowledgement');expect((await commands.retry()).acknowledge()).toBe(true);}
 const current=editorCurrent('project'),commands=createProjectEditorCommands(async()=>Response.json({data:editorNative('project','created')}),()=> 'created');commands.bind(()=>current);expect((await commands.send('projects',editorProjectBody)).acknowledge()).toBe(true);await expect(commands.send('projects',{...editorProjectBody,title:'Newer retained fields'})).rejects.toThrow('native version');
});
async function mountedProjectEditor(name:'ProjectEditor'|'TaskEditor',initial:ComponentProps<typeof ProjectEditor>|ComponentProps<typeof TaskEditor>){
 const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),values:unknown[]=[],effects=new Map<number,{dependencies?:unknown[];cleanup?:()=>void}>();let cursor=0,props=initial,purchases=projectControls(),scope=editorScope;const active=vi.fn();
 const useState=(initial:unknown)=>{const at=cursor++;if(!(at in values))values[at]=typeof initial==='function'?initial():initial;return [values[at],(value:unknown)=>{values[at]=typeof value==='function'?value(values[at]):value;}];},useRef=(initial:unknown)=>{const [ref]=useState(()=>({current:initial}));return ref;},effect=(run:()=>void|(()=>void),dependencies?:unknown[])=>{const at=cursor++,old=effects.get(at);if(!old||!dependencies||dependencies.some((value,index)=>value!==old.dependencies?.[index])){old?.cleanup?.();effects.set(at,{dependencies,cleanup:run()||undefined});}},router={refresh:vi.fn(),push:vi.fn()},ordinary=vi.fn(async()=>({id:'ordinary-original'}));
 const {announceWorkChange}=await import('@erpx/work-projection-ui/lib/work-refresh'),{registerUnsavedWork,contextIsSwitching}=await import('@erpx/work-projection-ui/lib/context-switch'),{localMinuteAt}=await import('@erpx/work-projection-ui/lib/calendar-timeline'),parts:string[]=[];
 for(const path of ['modules/projects/ui/src/components/use-project-editor-command.ts','modules/work-projection/ui/src/components/staff-work-controls.tsx']){const source=await readFile(new URL('../../../'+path,import.meta.url),'utf8'),file=ts.createSourceFile(path,source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);parts.push(...file.statements.filter(node=>ts.isFunctionDeclaration(node)).map(node=>node.getText(file)));}
 const code=ts.transpileModule(parts.join('\n'),{compilerOptions:{esModuleInterop: false, module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022,jsx:ts.JsxEmit.React,jsxFactory:'createElement',jsxFragmentFactory:'recordFragment'}}).outputText;
 class SubmittedFormData{constructor(private form:{values:Record<string,string>}){}get(name:string){return this.form.values[name]??null;}}
 const ports={createElement,recordFragment,useState,useRef,useEffect:effect,useLayoutEffect:effect,useTransition:()=>[false,(run:()=>void)=>run()],useRouter:()=>router,createProjectEditorCommands,useProjectEditorBoundary:()=>({source:scope,active}),announceWorkChange,registerUnsavedWork,contextIsSwitching,canonicalUiHref:wbsCanonical,...wbsFoundation,FormDisclosure:WbsDisclosure,useProjectPurchases:()=>purchases,projectPurchased:wbsPurchased,useStaffCommand:()=>({send:ordinary,busy:false,error:''}),useDisplayTimeZone:()=>({timeZone:'UTC',ready:true}),localMinuteAt,FormData:SubmittedFormData,PreferredDateTimeField:()=>null,readGuidedIntakeHandoff:()=>null,clearGuidedIntakeHandoff:()=>{},preparedTaskFields:()=>({})},owner=new Function(...Object.keys(ports),`const exports={};${code}\nreturn {Owner:${name},Recovery:ProjectEditorRecovery};`)(...Object.values(ports)) as {Owner:(props:typeof initial)=>ReactElement<Record<string,unknown>>;Recovery:ReactElement['type']};
 return {router,ordinary,active,Recovery:owner.Recovery,render:()=>{cursor=0;return owner.Owner(props);},props:(next:typeof initial,nextScope=scope,nextPurchases=purchases)=>{props=next;scope=nextScope;purchases=nextPurchases;},close:()=>effects.forEach(effect=>effect.cleanup?.())};
}
function editorForm(tree:ReactNode){const form=wbsNodes(tree).find(node=>node.type==='form');if(!form)throw Error('The actual editor form is missing');return form;}
test('actual Project editor withholds ORIGINAL JSON completion then rebases the native created ID while preserving newer form and close/reopen recovery',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let started!:()=>void,release!:()=>void,edit='first';const decoding=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;}),props:ComponentProps<typeof ProjectEditor>={base:'/holdings/holding',options:memberPickerDisplay,commandOwner:{companyId:'company',actorId:'owner'}},component=await mountedProjectEditor('ProjectEditor',props),form={isConnected:true,getAttribute:()=>edit,values:{title:'Original captured Project',description:'Original brief'}},calls:{url:string;body:string;key:string}[]=[];
 class OriginalJson extends Response{override async json(){started();await pause;return super.json();}}
 vi.stubGlobal('fetch',async(url:RequestInfo|URL,init?:RequestInit)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!;calls.push({url:String(url),body:String(init?.body),key});return calls.length===1?new OriginalJson(JSON.stringify({data:editorNative('project',key)})):Response.json({data:calls.length===2?editorNative('project',key):{id:`project-${calls[0].key}`,version:2}});});
 try{
  let tree=component.render();(editorForm(tree).props.onChangeCapture as ()=>void)();tree=component.render();(editorForm(tree).props.onSubmit as (event:unknown)=>void)({preventDefault(){},currentTarget:form});await decoding;browser.node.dataset.workRevision='changed';release();await vi.waitFor(()=>{tree=component.render();expect(wbsNodes(tree).some(node=>node.type===component.Recovery&&node.props.pending)).toBe(true);});expect(component.router.push).not.toHaveBeenCalled();expect(component.router.refresh).not.toHaveBeenCalled();expect(browser.events).toEqual([]);
  edit='newer';form.values.title='Newer local Project title';(editorForm(tree).props.onChangeCapture as ()=>void)();tree=component.render();(wbsNodes(tree).find(node=>node.props.children==='Close and retain Project form')!.props.onClick as ()=>void)();component.props(props,{...editorScope,available:false},projectControls(false,false));tree=component.render();expect(wbsNodes(tree).find(node=>node.type===WbsDisclosure)!.props.dismissDisabled).toBe(true);(wbsNodes(tree).find(node=>node.props.children==='Reopen retained Project form')!.props.onClick as ()=>void)();tree=component.render();browser.node.dataset.workRevision='1';await (wbsNodes(tree).find(node=>node.type===component.Recovery&&node.props.pending)!.props.retry as ()=>Promise<unknown>)();tree=component.render();expect(calls[1]).toEqual(calls[0]);expect(form.values.title).toBe('Newer local Project title');expect(component.router.push).not.toHaveBeenCalled();expect(component.router.refresh).toHaveBeenCalledTimes(1);expect(browser.events.filter(event=>event.type==='erpx:record-command-saved')).toEqual([]);
  component.props(props,editorScope,projectControls());tree=component.render();(editorForm(tree).props.onSubmit as (event:unknown)=>void)({preventDefault(){},currentTarget:form});await vi.waitFor(()=>{tree=component.render();expect(component.router.push).toHaveBeenCalledTimes(1);});expect(calls[2].url).toBe(`/api/v1/holdings/holding/projects/project-${calls[0].key}`);expect(JSON.parse(calls[2].body)).toMatchObject({title:'Newer local Project title',expectedVersion:1});expect(calls[2].key).not.toBe(calls[0].key);expect(wbsHasUnsavedWork()).toBe(false);
 }finally{component.close();}
});
test('actual Project Task editor cannot switch an unknown request to standalone/routine and retains first native identity instead of duplicating a newer task',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';const props:ComponentProps<typeof TaskEditor>={base:'/holdings/holding',options:memberPickerDisplay,projects:[{id:'project',title:'Actual Project'}],userId:'owner',companyId:'company',initialProjectId:'project'},component=await mountedProjectEditor('TaskEditor',props),calls:{url:string;body:string;key:string}[]=[];let edit='first';const form={isConnected:true,getAttribute:()=>edit,values:{title:'Original Project task',description:'Original instructions',projectId:'project',recordKind:'task'}};
 vi.stubGlobal('fetch',async(url:RequestInfo|URL,init?:RequestInit)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!;calls.push({url:String(url),body:String(init?.body),key});if(calls.length===1)throw Error('Original task result lost');return Response.json({data:calls.length===2?editorNative('task',key):{id:`task-${calls[0].key}`,state:'ready',version:2}});});
 try{
  let tree=component.render();(editorForm(tree).props.onChangeCapture as ()=>void)();tree=component.render();(editorForm(tree).props.onSubmit as (event:unknown)=>void)({preventDefault(){},currentTarget:form});await vi.waitFor(()=>{tree=component.render();expect(wbsNodes(tree).some(node=>node.type===component.Recovery&&node.props.pending)).toBe(true);});const project=wbsNodes(tree).find(node=>node.type===wbsFoundation.Select&&node.props.name==='projectId')!,kind=wbsNodes(tree).find(node=>node.type===wbsFoundation.Select&&node.props.name==='recordKind')!;expect(project.props.disabled).toBe(true);expect(kind.props.disabled).toBe(true);(project.props.onChange as (event:unknown)=>void)({target:{value:''}});(kind.props.onChange as (event:unknown)=>void)({target:{value:'routine'}});tree=component.render();expect(wbsNodes(tree).find(node=>node.type===wbsFoundation.Select&&node.props.name==='projectId')!.props.value).toBe('project');expect(wbsNodes(tree).find(node=>node.type===wbsFoundation.Select&&node.props.name==='recordKind')!.props.value).toBe('task');expect(component.ordinary).not.toHaveBeenCalled();
  edit='newer';form.values.title='Newer Project task title';const title=wbsNodes(tree).find(node=>node.type===wbsFoundation.TextInput&&node.props.name==='title')!;(title.props.onChange as (event:unknown)=>void)({target:{value:form.values.title}});(editorForm(tree).props.onChangeCapture as ()=>void)();component.props(props,{...editorScope,available:false},projectControls(false,false));tree=component.render();expect(wbsNodes(tree).some(node=>node.type===component.Recovery&&node.props.pending)).toBe(true);await (wbsNodes(tree).find(node=>node.type===component.Recovery&&node.props.pending)!.props.retry as ()=>Promise<unknown>)();tree=component.render();expect(calls[1]).toEqual(calls[0]);expect(component.router.push).not.toHaveBeenCalled();expect(wbsNodes(tree).find(node=>node.type===wbsFoundation.TextInput&&node.props.name==='title')!.props.value).toBe('Newer Project task title');
  component.props(props,editorScope,projectControls());tree=component.render();(editorForm(tree).props.onSubmit as (event:unknown)=>void)({preventDefault(){},currentTarget:form});await vi.waitFor(()=>{tree=component.render();expect(component.router.push).toHaveBeenCalledTimes(1);});expect(calls[2].url).toBe(`/api/v1/holdings/holding/staff-tasks/task-${calls[0].key}/revise`);expect(JSON.parse(calls[2].body)).toMatchObject({title:'Newer Project task title',expectedVersion:1,projectId:'project'});expect(component.ordinary).not.toHaveBeenCalled();
 }finally{component.close();}
});
test('actual opt-in Project owner boundary retains the same mounted editor only after real dirty/command admission; initial unavailable remains empty',async()=>{
 const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),source=await readFile(new URL("../../../modules/projects/ui/src/components/project-editor-boundary.tsx",import.meta.url),'utf8'),file=ts.createSourceFile('boundary.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),fn=file.statements.find(node=>ts.isFunctionDeclaration(node)&&node.name?.text==='ProjectEditorBoundary')!,code=ts.transpileModule(fn.getText(file),{compilerOptions:{esModuleInterop: false, module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022,jsx:ts.JsxEmit.React,jsxFactory:'createElement'}}).outputText,values:unknown[]=[];let cursor=0;const context='actual-project-context',useState=(initial:unknown)=>{const at=cursor++;if(!(at in values))values[at]=initial;return [values[at],(value:unknown)=>{values[at]=typeof value==='function'?value(values[at]):value;}];},Boundary=new Function('createElement','useState','useCallback','cloneElement','isValidElement','ProjectEditorContext',`const exports={};${code}\nreturn ProjectEditorBoundary;`)(createElement,useState,(callback:unknown)=>callback,editorCloneElement,isValidElement,context) as (props:{source:ProjectEditorScope;children:ReactNode})=>ReactElement<{value:{source:ProjectEditorScope;active:(value:boolean)=>void};children:ReactNode}>,child=createElement('form',{key:'project-editor-id','data-owner-id':'same-native-editor'}),render=(source:ProjectEditorScope,children:ReactNode)=>{cursor=0;return Boundary({source,children});};
 let tree=render({...editorScope,available:false},null);expect(tree.props.children).toBeNull();tree=render(editorScope,child);tree=render(editorScope,child);tree.props.value.active(true);tree=render({...editorScope,available:false},null);expect(tree.props.children).toBe(child);expect(tree.props.value.source.available).toBe(false);const refreshed=createElement('form',{key:'standalone-version-2','data-owner-id':'same-native-editor'});tree=render({...editorScope,available:true},refreshed);expect(isValidElement(tree.props.children)&&tree.props.children.key).toBe(child.key);tree.props.value.active(false);tree=render(editorScope,refreshed);expect(tree.props.children).toBe(refreshed);tree=render({...editorScope,available:false},null);expect(tree.props.children).toBeNull();
});

test.each([
 {name:'task creation route',path:'staff-tasks',code:'TASK_ROUTE_INVALID',record:null,routine:false},
 {name:'routine creation route',path:'routine-templates',code:'TASK_ROUTE_INVALID',record:null,routine:true},
 {name:'reviewed task update',path:'staff-tasks/actual-reviewed',code:'TASK_REVIEW_REQUIRED',record:{kind:'task' as const,id:'actual-reviewed',version:3,projectId:'project',state:'draft'},routine:false},
 {name:'reviewed task revision reason',path:'staff-tasks/actual-reviewed/revise',code:'REVISION_REASON_REQUIRED',record:{kind:'task' as const,id:'actual-reviewed',version:3,projectId:'project',state:'in_progress'},routine:false},
].flatMap(scenario=>[false,true].map(unknown=>({...scenario,unknown}))))('closed $name releases only its first source-proven editable422; prior unknown $unknown stays exact',async scenario=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let number=0,key=0;const calls:{body:string;key:string}[]=[],current={...editorCurrent('task'),record:scenario.record,scope:{...editorScope,record:scenario.record}},first={...editorTaskBody,expectedVersion:scenario.record?.version??1,...(scenario.routine||scenario.code==='REVISION_REASON_REQUIRED'?{completionApprovers:['reviewer'],dueAt:'2026-10-18T12:00:00Z'}:{}),...(scenario.routine?{published:true}:{})},commands=createProjectEditorCommands(async(_url,init)=>{const id=new Headers(init?.headers).get('Idempotency-Key')!,input=JSON.parse(String(init?.body));calls.push({body:String(init?.body),key:id});number++;if(scenario.unknown&&number===1)throw Error('Original native result lost');if(number===(scenario.unknown?2:1))return Response.json({error:{code:scenario.code,message:'Correct the actual independent route or reason'}},{status:422});return Response.json({data:{id:scenario.record?.id??`${scenario.routine?'routine':'task'}-${id}`,version:scenario.record?scenario.record.version+1:1,...(scenario.routine?{}:{state:input.startApprovers.length+input.completionApprovers.length?'draft':'ready'})}});},()=>`editable-${++key}`);commands.bind(()=>current);
 if(scenario.unknown)await expect(commands.send(scenario.path,first)).rejects.toThrow('lost');await expect(scenario.unknown?commands.retry():commands.send(scenario.path,first)).rejects.toThrow('Correct the actual');expect(commands.hasPending()).toBe(scenario.unknown);expect(browser.events).toEqual([]);
 const corrected={...first,completionApprovers:['reviewer'],dueAt:'2026-10-18T12:00:00Z',reason:'Actual independent review and material revision reason'};
 if(scenario.unknown){await expect(commands.send(scenario.path,corrected)).rejects.toThrow('Recover the original');expect((await commands.retry()).acknowledge()).toBe(true);expect(calls[2]).toEqual(calls[0]);expect(key).toBe(1);}
 else{expect((await commands.send(scenario.path,corrected)).acknowledge()).toBe(true);expect(calls[1].key).not.toBe(calls[0].key);expect(calls[1].body).not.toBe(calls[0].body);expect(key).toBe(2);}
 expect(browser.events).toEqual([]);
});

import {createServer,type IncomingMessage,type ServerResponse} from 'node:http';
import type {AddressInfo} from 'node:net';
import {nativeProjectCommand} from '../../../modules/projects/server/src/public/native-project-commands';
vi.mock('server-only',()=>({}));
describe('Native Projects command transport',()=>{
 const reserved=new Set([3000,3001,3100,3101,3103,5432,5433,5435,8080]);
 const projectContext=(overrides:Record<string,unknown>={})=>({userId:'user',holdingId:'h001',companyId:'company',branchId:null,departmentId:null,branchSlug:null,departmentSlug:null,assignmentId:'assignment',assignmentVersion:3,revision:7,role:'owner',assignmentScopeKind:'holding',modules:['projects'],permissions:['records.write'],expiresAt:Date.now()+60_000,...overrides});
 const projectHeaders=()=>new Headers({host:'acme.example.com',origin:'https://acme.example.com',cookie:'__Host-erpx-product=session','idempotency-key':'command-key-1234','x-erpx-context-company':'company','x-erpx-context-assignment':'assignment','x-erpx-context-revision':'7','x-erpx-context-assignment-version':'3'});
 const projectRequest=()=>new Request('https://acme.example.com/api/v1/holdings/acme/projects/project/work-logs',{method:'POST',headers:projectHeaders(),body:JSON.stringify({workDate:'2026-09-12',minutes:45})});
 const command=()=>nativeProjectCommand(projectRequest(),'acme',{operation:'work-log.save',projectId:'project',key:'command-key-1234',body:{workDate:'2026-09-12',minutes:45}});
 let server:ReturnType<typeof createServer>|undefined,received:{url?:string;headers?:IncomingMessage['headers'];body?:string}|undefined;
 beforeEach(async()=>{
  received=undefined;
  const handler=async(req:IncomingMessage,res:ServerResponse)=>{
   const chunks:Buffer[]=[];for await(const chunk of req)chunks.push(Buffer.from(chunk));
   received={url:req.url,headers:req.headers,body:Buffer.concat(chunks).toString('utf8')};
   const reply=await (globalThis as unknown as {__projectCommandReply?:()=>Promise<{status:number;value:unknown}>}).__projectCommandReply?.();
   const {status,value}=reply??{status:200,value:{data:{id:'project-time-command-key-1234',version:1,state:'submitted'},context:projectContext()}};
   res.writeHead(status,{'content-type':'application/json'});res.end(JSON.stringify(value));
  };
  for(;;){
   server=createServer((req,res)=>{void handler(req,res);});
   await new Promise<void>(resolve=>server!.listen(0,'127.0.0.1',resolve));
   const port=(server.address() as AddressInfo).port;
   if(!reserved.has(port)&&!(port>=3200&&port<=3299)){
    process.env.ERPX_NATIVE_PROJECTS_CONFIG=JSON.stringify({privateBaseUrl:`http://127.0.0.1:${port}`,timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]});break;
   }
   await new Promise<void>(resolve=>server!.close(()=>resolve()));
  }
 });
 afterEach(async()=>{
  delete process.env.ERPX_NATIVE_PROJECTS_CONFIG;
  delete (globalThis as unknown as {__projectCommandReply?:unknown}).__projectCommandReply;
  if(server)await new Promise<void>(resolve=>server!.close(()=>resolve()));
 });
 it('forwards the exact owner path, cookie, origin, context and command key',async()=>{
  const receipt=await command();
  expect(receipt).toEqual({id:'project-time-command-key-1234',version:1,state:'submitted'});
  expect(received?.url).toBe('/api/v1/holdings/acme/projects/project/work-logs');
  expect(received?.headers?.cookie).toBe('__Host-erpx-product=session');
  expect(received?.headers?.origin).toBe('https://acme.example.com');
  expect(received?.headers?.['idempotency-key']).toBe('command-key-1234');
  expect(received?.headers?.['x-erpx-context-company']).toBe('company');
  expect(received?.headers?.['x-erpx-context-revision']).toBe('7');
  expect(received?.body).toBe(JSON.stringify({workDate:'2026-09-12',minutes:45}));
 });
 it('rejects a changed native context and a mismatched receipt identity',async()=>{
  (globalThis as unknown as {__projectCommandReply?:()=>Promise<{status:number;value:unknown}>}).__projectCommandReply=async()=>({status:200,value:{data:{id:'project-time-command-key-1234',version:1,state:'submitted'},context:projectContext({revision:8})}});
  await expect(command()).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED',status:409});
  (globalThis as unknown as {__projectCommandReply?:()=>Promise<{status:number;value:unknown}>}).__projectCommandReply=async()=>({status:200,value:{data:{id:'different',version:1,state:'submitted'},context:projectContext()}});
  await expect(command()).rejects.toMatchObject({code:'NATIVE_PROJECTS_UNAVAILABLE',status:503});
 });
 it('surfaces a bounded owner denial without accepting its body as a receipt',async()=>{
  (globalThis as unknown as {__projectCommandReply?:()=>Promise<{status:number;value:unknown}>}).__projectCommandReply=async()=>({status:422,value:{error:{code:'PROJECT_TIME_DAILY_LIMIT',message:'Total submitted and approved project time cannot exceed 24 hours.'}}});
  await expect(command()).rejects.toMatchObject({code:'PROJECT_TIME_DAILY_LIMIT',status:422});
 });
 it('refuses an unconfigured Holding origin and a short command key before sending',async()=>{
  const foreign=new Request('https://other.example.com/api/v1/holdings/acme/projects/project/work-logs',{method:'POST',headers:new Headers({...Object.fromEntries(projectHeaders()),host:'other.example.com'})});
  await expect(nativeProjectCommand(foreign,'acme',{operation:'work-log.save',projectId:'project',key:'command-key-1234',body:{}})).rejects.toMatchObject({code:'NOT_FOUND',status:404});
  await expect(nativeProjectCommand(projectRequest(),'acme',{operation:'work-log.save',projectId:'project',key:'short',body:{}})).rejects.toMatchObject({code:'PROJECTS_REQUEST_INVALID',status:422});
 });
});
it('keeps one fixed Projects executive-evidence projection for the search and by-id readers',async()=>{
 const {readFile}=await import('node:fs/promises');
 const source=await readFile(new URL('../../../modules/projects/server/src/adapters/executive-main-evidence-sources.ts',import.meta.url),'utf8');
 expect(source).toContain('projects_rd_exec_milestone_search_open');
 expect(source).toContain('projects_rd_exec_dependency_search_open');
 expect(source).not.toContain('const milestoneEvidenceSelect');
 expect(source).not.toContain('const dependencyEvidenceSelect');
 await expect(readFile(new URL('../../../modules/projects/server/src/adapters/read-tail-r38.ts',import.meta.url),'utf8')).rejects.toThrow();
 expect(source).not.toContain("const milestoneEvidenceSelect = evidenceProjectionHead('milestone');");
 expect(source).not.toContain("const dependencyEvidenceSelect = evidenceProjectionHead('dependency');");
 expect(source).not.toContain('SELECT m.id,m.project_id,p.title project_title');
 expect(source.match(/projects_rd_exec_milestone_search_/g)).toHaveLength(8);
 expect(source.match(/projects_rd_exec_dependency_search_/g)).toHaveLength(8);
});
it('keeps one byte-identical literal per Projects actual-evidence and blocker family',async()=>{
 const {readFile}=await import('node:fs/promises');
 const source=await readFile(new URL('../../../modules/projects/server/src/adapters/executive-main-evidence-sources.ts',import.meta.url),'utf8');
 const count=(token:string)=>source.split(token).length-1;
 await expect(readFile(new URL('../../../modules/projects/server/src/adapters/read-tail-r38.ts',import.meta.url),'utf8')).rejects.toThrow();
 expect(count('const projectActualHoursEvidenceFrom =')).toBe(0);
 expect(count('projectActualHoursEvidenceFrom(projectSource.sql)')).toBe(0);
 expect(count('const projectPostedCostEvidenceHead =')).toBe(0);
 expect(count('${projectPostedCostEvidenceHead}')).toBe(0);
 expect(source).toContain('projects_rd_exec_actual_hours_search_open');
 expect(source).toContain('projects_rd_exec_posted_cost_search_open');
 expect(count('const projectDependencyBlockerLateral =')).toBe(0);
 expect(count('projectDependencyBlockerLateral(projectSource.sql)')).toBe(0);
 expect(source).not.toContain('SELECT l.id,l.project_id,p.title project_title');
 expect(source).not.toContain('SELECT a.id,a.project_id,p.title project_title');
 expect(count("SELECT jsonb_agg(jsonb_build_object('id',pr.id")).toBe(0);
 const native=await readFile(new URL('../../../modules/projects/server/src/adapters/native_read_sql.rs',import.meta.url),'utf8');
 expect(native).toContain("SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items");
 expect(native).toContain('SELECT l.id,l.project_id,p.title project_title');
 expect(native).toContain('SELECT a.id,a.project_id,p.title project_title');
});
it('keeps one shared definition per byte-identical Projects collaboration-home SQL family',async()=>{
 const {readFile}=await import('node:fs/promises');
 const source=await readFile(new URL('../../../modules/projects/server/src/adapters/collaboration-home-sources.ts',import.meta.url),'utf8');
 const count=(token:string)=>source.split(token).length-1;
 expect(source).not.toContain('projectMemberScopeGuard(projectMemberScopeSql)');
 expect(source).toContain('projects_guard_member_scope');
 expect(source).not.toContain("import {projectAssignmentScopeSql} from '@erpx/projects-server/adapters/package-obligations';");
 expect(source).not.toContain("import {membersJsonSql} from '@erpx/projects-server/adapters/social-purchase-sources';");
 expect(source).not.toContain('const workforceActorScope');
 expect(source).not.toContain('const projectAudienceClock');
 expect(count('(p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))')).toBe(0);
 expect(count('CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope')).toBe(0);
 expect(count("'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id)")).toBe(0);
 expect(count('WITH project_audience_clock AS MATERIALIZED(${clockNowMsHead()})')).toBe(0);
 expect(count('WITH project_audience_clock AS MATERIALIZED(SELECT ${packageClockSql} now_ms)')).toBe(0);
 expect(source).not.toContain("import {clockNowMsHead} from './read-tail-r41';");
 expect(count('${projectMemberScopeSql}')).toBe(0);
 expect(source).not.toContain('p.company_id=workforce_actor_scope.company_id');
 expect(source).not.toContain('scope.where');
 expect(source).not.toContain('.prepare(');
 expect(source).toContain('projects_rd_collaboration_home_projects');
 expect(source).toContain('nativeProjectReadFirst<{image:string}>(dispatch.kind');
 expect(count('${workforceActorScope}')).toBe(0);
 expect(count('${projectAudienceClock}')).toBe(0);
 expect(count('${membersJsonSql}')).toBe(0);
 expect(count("projectAssignmentScopeSql('workforce_actor_scope')")).toBe(0);
 expect(count("const projectsIdTitleOptions = 'SELECT p.id,p.title FROM staff_projects p';")).toBe(0);
 expect(count('SELECT p.id,p.title FROM staff_projects p')).toBe(0);
 expect(count('${projectsIdTitleOptions}')).toBe(0);
});
it('retires the TS member-scope fragments behind the native member-scope guard',async()=>{
 const {readFile}=await import('node:fs/promises');
 const count=(text:string,token:string)=>text.split(token).length-1;
 const defs=await readFile(new URL('../../../modules/projects/server/src/adapters/project-read-projections.ts',import.meta.url),'utf8');
 const home=await readFile(new URL('../../../modules/projects/server/src/adapters/collaboration-home-sources.ts',import.meta.url),'utf8');
 const ops=await readFile(new URL('../../../modules/projects/server/src/adapters/operations-staff-tasks-facts.ts',import.meta.url),'utf8');
 expect(count(defs,'export const projectMemberScopeGuard =')).toBe(0);
 expect(count(defs,'export const projectMemberScopeSql =')).toBe(0);
 expect(count(home,'projects_guard_member_scope')).toBe(1);
 expect(count(ops,'projects_guard_member_scope')).toBe(1);
 expect(count(home,'projectMemberScopeGuard(projectMemberScopeSql)')).toBe(0);
 expect(count(ops,'projectMemberScopeGuard(projectMemberScopeSql)')).toBe(0);
 expect(count(home,'EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=? AND p.company_id=? AND ${projectMemberScopeSql})')).toBe(0);
 expect(count(ops,'EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=? AND p.company_id=? AND (p.owner_user_id=?')).toBe(0);
});
it('retires the TS row-source prefix with the native settlement read (lane 902)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const source=await readFile(new URL('../../../modules/projects/server/src/adapters/package-obligations.ts',import.meta.url),'utf8');
 const count=(token:string)=>source.split(token).length-1;
 // The dead SELECT * prefix and its projectRowsSql export are gone; the
 // settlement read runs through the Rust projects_rd_package_obligations kind.
 expect(count('SELECT * FROM ')).toBe(0);
 expect(count('tableRowsSql')).toBe(0);
 expect(count('projectRowsSql')).toBe(0);
 expect(source).toContain('projects_rd_package_obligations');
});

it('keeps one byte-identical alias-parameterized family for the Projects closed root-owner projections',async()=>{
 const {readFile}=await import('node:fs/promises');
 process.env.ERPX_NATIVE_PROJECTS_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3198',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]});
 const {setNativeProjectReadTransportForTest}=await import('../../../modules/projects/server/src/adapters/native-projects-read');
 const oracle:Record<string,string>={projects_rd_final_root_members:"SELECT \"project_id\",\"user_id\",\"added_by\",\"created_at\" FROM staff_project_members",projects_rd_final_root_projects:"SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"description\",\"owner_user_id\",\"version\",\"created_at\",\"updated_at\",\"lifecycle_status\" FROM staff_projects"};
 setNativeProjectReadTransportForTest(async(_url,init)=>{const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};const sql=oracle[body.kind];if(!sql)throw new Error(`unstubbed fragment kind ${body.kind}`);return new Response(JSON.stringify({data:{statements:[{sql,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});});
 const {finalRootOwnerProjectionSources}=await import('../../../modules/projects/server/src/adapters/final-root-owner-projection-sources');
 const sources=await finalRootOwnerProjectionSources();
 expect(sources.staff_project_members).toBe('SELECT "project_id","user_id","added_by","created_at" FROM staff_project_members');
 expect(sources.staff_projects).toBe('SELECT "id","company_id","branch_id","department_id","title","description","owner_user_id","version","created_at","updated_at","lifecycle_status" FROM staff_projects');
 const source=await readFile(new URL('../../../modules/projects/server/src/adapters/final-root-owner-projection-sources.ts',import.meta.url),'utf8');
 const count=(token:string)=>source.split(token).length-1;
 expect(count('const quotedProjection =')).toBe(0);
 expect(count('projects_rd_final_root_')).toBe(2);
 expect(count('SELECT "project_id"')).toBe(0);
 expect(count('SELECT "id"')).toBe(0);
});
it('keeps one byte-identical native-source identity probe for the Projects record readers',async()=>{
 const {readFile}=await import('node:fs/promises');
 const source=await readFile(new URL('../../../modules/projects/server/src/adapters/record-purchases.ts',import.meta.url),'utf8');
 const count=(token:string)=>source.split(token).length-1;
 // Fam3: the TS nativeSourceIdentity fill retired; each surface fetches
 // its byte-identical registered fragment kind exactly once.
 expect(count('const nativeSourceIdentity =')).toBe(0);
 expect(count('nativeSourceIdentity(')).toBe(0);
 expect(count('projects_rd_native_source_identity')).toBe(0);
 expect(count('projects_rd_fragment_record_identity_records')).toBe(1);
 expect(count('projects_rd_fragment_record_identity_staff')).toBe(1);
 expect(count('projects_rd_fragment_record_identity_inbox')).toBe(1);
 expect(count('projects_rd_fragment_record_relevant_staff')).toBe(1);
 expect(count('projects_rd_fragment_record_relevant_inbox')).toBe(1);
 expect(source).not.toContain('EXISTS(SELECT 1 FROM (${nativeSources}) project_source_identity WHERE project_source_identity.id=${id})');
 expect(source).not.toContain('database.prepare(`SELECT 1 FROM (${nativeSources}) native WHERE id=?`)');
});
it('retires the TS record source visibility read for the Rust native kind (R8W297)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const read=async(name:string)=>readFile(new URL(`../../../modules/projects/server/src/${name}`,import.meta.url),'utf8');
 const purchases=await read('adapters/record-purchases.ts'),bridge=await read('adapters/native-projects-read.ts'),readsRs=await read('adapters/native_read_sql.rs'),pubRs=await read('public/native_read_sql.rs');
 const count=(src:string,token:string)=>src.split(token).length-1;
 // TS copy is gone: no workspace-record visibility function and no SQL
 // composed on either allowed TS surface; the single-record gate runs
 // through the Rust kind from the composition consumer.
 expect(count(purchases,'requireProjectWorkspaceRecordRead')).toBe(0);
 expect(count(purchases,'project_source_viewer')).toBe(0);
 expect(purchases.split('SELECT ').length-1).toBe(0);
 expect(bridge.split('SELECT ').length-1).toBe(0);
 expect(count(bridge,'projects_rd_record_source_visibility')).toBe(0);
 // Rust owns the read: kind, seven binds, byte pin and the public port.
 expect(readsRs).toContain('pub const RD_RECORD_SOURCE_VISIBILITY: &str = "projects_rd_record_source_visibility";');
 expect(readsRs).toContain('kind: RD_RECORD_SOURCE_VISIBILITY, sql: SQL_RD_RECORD_SOURCE_VISIBILITY, bind_count: 7');
 expect(readsRs).toContain('fn record_source_visibility_matches_the_retired_render()');
 expect(readsRs).toContain('assert_eq!(read.sql.len(), 15940);');
 expect(pubRs).toContain('pub use crate::adapters::native_read_sql::*;');
});
it('retires the grouped metric projection family for the Projects executive reads (all-native census dispatch)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const source=await readFile(new URL('../../../modules/projects/server/src/adapters/executive-metric-projections.ts',import.meta.url),'utf8');
 const count=(token:string)=>source.split(token).length-1;
 expect(count('const groupedMetricSelect =')).toBe(0);
 expect(count('groupedMetricSelect(label,')).toBe(0);
 expect(count('SELECT min(${label}) label,count(*)::text value,count(*)::text count_value')).toBe(0);
 expect(count('SELECT min(${label}) label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value')).toBe(0);
 expect(count('SELECT min(${label}) label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value')).toBe(0);
});
it('pins the exec-metric census dispatch against the Rust registry, posted-cost binds and fail-closed shapes (OCW1001)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const read=async(name:string)=>readFile(new URL(`../../../modules/projects/server/src/adapters/${name}`,import.meta.url),'utf8');
 const exec=await read('executive-metric-projections.ts');
 const bridge=await read('native-projects-read.ts');
 const readsRs=await read('native_read_sql.rs');
 const planRs=await read('native_read_plan.rs');
 // No TS-composed SQL remains in either allowed TS file: every statement
 // crosses as a typed kind to the Rust planner and runs on the caller's unit.
 expect(exec.split('SELECT ').length-1).toBe(0);
 expect(bridge.split('SELECT ').length-1).toBe(0);
 expect(exec.split('.prepare(').length-1).toBe(0);
 expect(bridge.split('.prepare(').length-1).toBe(0);
 // The 56 dispatched kinds are an exact bijection with the Rust registry:
 // 42 fixed kinds in native_read_sql.rs plus the 14 engineering templates.
 const tsKinds=new Set([...exec.matchAll(/projects_rd_exec_metric_[a-z0-9_]+/g)].map(m=>m[0]));
 const rsKinds=(src:string)=>new Set([...src.matchAll(/pub const RD_[A-Z0-9_]+: &str = "(projects_rd_exec_metric_[a-z0-9_]+)";/g)].map(m=>m[1]));
 const fixed=rsKinds(readsRs), eng=rsKinds(planRs);
 expect(fixed.size).toBe(42);
 expect(eng.size).toBe(14);
 expect([...eng].every(k=>k.endsWith('_eng'))).toBe(true);
 expect(tsKinds).toEqual(new Set([...fixed,...eng]));
 // Posted-cost binds keep the retired order: 10 open (scope+currency+range),
 // 16 enforced/prod (the 6-arg purchase-source prefix adds the finance arm).
 const kindOfConst=new Map([...readsRs.matchAll(/pub const (RD_[A-Z0-9_]+): &str = "(projects_rd_[a-z0-9_]+)";/g)].map(m=>[m[1],m[2]]));
 const binds=new Map([...readsRs.matchAll(/NativeReadStatement \{ kind: (RD_[A-Z0-9_]+), sql: [A-Z0-9_]+, bind_count: (\d+) \}/g)].map(m=>[kindOfConst.get(m[1])!,Number(m[2])]));
 for(const shape of ['default','month','project']){
  expect(binds.get(`projects_rd_exec_metric_posted_cost_open_${shape}`)).toBe(10);
  expect(binds.get(`projects_rd_exec_metric_posted_cost_enforced_${shape}`)).toBe(16);
  expect(binds.get(`projects_rd_exec_metric_posted_cost_enforced_${shape}_prod`)).toBe(16);
 }
 // Fallback shapes are census-collapsed kinds, never a TS render: unknown
 // breakdowns fall to DEFAULT (posted-cost/actual-hours/dependency) or OTHER
 // (overdue), and an unknown metric fails closed before any execution.
 expect(exec).toContain("breakdown === 'default' ? 'DEFAULT' : 'OTHER'");
 expect(exec).toContain("sel('projects_rd_exec_metric_posted_cost_open_default'");
 expect(exec.split('return null;').length-1).toBe(1);
 expect(exec).toContain("if(!planned)throw new ApiError(503,'PROJECTS_NATIVE_READ_UNAVAILABLE'");
 expect(exec).not.toContain('groupedMetricSelect');
});
it('retirement:ts-statements stays strictly below the r23 BEFORE=125 baseline',async()=>{
 const {readFileSync,readdirSync}=await import('node:fs');
 const {resolve}=await import('node:path');
 const root=resolve(__dirname,'../../../modules/projects/server/src');
 let total=0;
 const walk=(dir:string)=>{
  for(const entry of readdirSync(dir,{withFileTypes:true})){
   const path=resolve(dir,entry.name);
   if(entry.isDirectory())walk(path);
   else if(entry.name.endsWith('.ts'))total+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
  }
 };
 walk(root);
 expect(total).toBeLessThan(125);
 expect(total).toBeLessThanOrEqual(124);
});
