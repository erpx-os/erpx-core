import {afterEach,beforeEach,describe,expect,it,test,vi} from 'vitest';
import {createElement,isValidElement,type ComponentProps,type ReactElement,type ReactNode} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {ProjectPurchaseProvider,useProjectPurchases} from '@erpx/projects-ui/components/purchase-context';
import {ProjectMilestoneConsole} from '@erpx/projects-ui/components/project-milestones';
import {ProjectActualsConsole} from '@erpx/projects-ui/components/project-actuals';
import {ProjectStructureConsole} from '@erpx/projects-ui/components/project-structure-console';
import {createProjectCommandFetch,projectFormUnchanged} from '@erpx/projects-ui/lib/project-command';
import type {ProjectPurchaseControls} from '@erpx/projects-ui/lib/purchase-controls';
import type {ProjectGraph} from '@erpx/projects-server/public/project-structure';
const projectPageReads=vi.hoisted(()=>({presentation:vi.fn(),graph:vi.fn(),handoffs:vi.fn(),costs:vi.fn(),sources:vi.fn()}));
vi.mock("@erpx/work-projection-server/public/presentation-context-queries",()=>({staffPresentationQueries:()=>projectPageReads.presentation()}));
vi.mock("@erpx/projects-server/public/project-structure",()=>({projectGraph:(...args:unknown[])=>projectPageReads.graph(...args),projectHandoffs:(...args:unknown[])=>projectPageReads.handoffs(...args)}));
vi.mock("@erpx/projects-server/public/project-actuals",()=>({listProjectCostAllocations:(...args:unknown[])=>projectPageReads.costs(...args),listProjectCostSources:(...args:unknown[])=>projectPageReads.sources(...args)}));
vi.mock("@erpx/projects-ui/public/native-project-wbs-owned",()=>({ownedProjectWbs:async()=>undefined,ownedProjectHandoffs:async()=>[]}));
import ProjectDetailPage from '@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/projects/[id]/screen';
import ProjectCollectionPage from '@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/projects/screen';
import {ProjectEditor,StaffPicker} from '@erpx/work-projection-ui/components/staff-work-controls';
import {ProjectEditor as LoadedProjectEditor} from '@erpx/records-ui/components/loaders/modules--staff-work-controls';
import {ProjectMilestoneConsole as LoadedProjectMilestoneConsole} from '@erpx/records-ui/components/loaders/modules--project-milestones';
import {ProjectStructureConsole as LoadedProjectStructureConsole} from '@erpx/records-ui/components/loaders/modules--project-structure-console';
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
function graphForUi():ProjectGraph{const task={id:'task',title:'Actual project task',state:'completed',version:1,assignee_user_id:'member',milestone_id:'milestone',binding_version:1};return {project,packages:[{...milestone,wbs:'1',depth:0,tasks:[task],approvedMinutes:30,costByCurrency:{THB:'987654321'}}],tasks:[task],actuals:[],edges:[],unassignedTasks:[],canReadCosts:true,isProjectOwner:true,totals:{approvedMinutes:30,costByCurrency:{THB:'987654321'}}};}
describe('Project purchase presentation',()=>{
 test('retains active WBS edits and history while draining permits completion but prevents new or reopened work',()=>{
  const render=(purchases?:ProjectPurchaseControls)=>projectHtml(createElement(ProjectMilestoneConsole,{base:'/holdings/holding',projectId:'project',projectOwnerId:'owner',members:['member'],people:[staff],milestones:[milestone,{...milestone,id:'completed',state:'completed'}],canManage:true}),purchases);
  for(const controls of [undefined,projectControls()]){const html=render(controls);for(const label of ['Add a milestone','Complete','Start','Cancel','Edit','Reopen'])expect(html).toContain(label);}
  const draining=render(projectControls(false,true));for(const label of ['Delivery','Complete','Start','Cancel'])expect(draining).toContain(label);for(const label of ['Add a milestone','Reopen','>Edit<'])expect(draining).not.toContain(label);
  const retained=render(projectControls(false,false));expect(retained).toContain('Delivery');for(const label of ['Add a milestone','>Complete<','>Start<','>Cancel<','Reopen','>Edit<'])expect(retained).not.toContain(label);
 });
 test('Projects-only WBS and retained time handoff do not expose a missing cost add-on',()=>{
  const html=projectHtml(createElement(ProjectStructureConsole,{base:'/holdings/holding',graph:graphForUi(),handoffs:[],actorId:'owner',people:[staff],members:['member'],workLogs:[],costAllocations:[],canWriteCosts:true}),projectControls(false,true,false));expect(html).toContain('Current project work package hierarchy');expect(html).toContain('30 approved minutes');expect(html).toContain('Remove from package');expect(html).toContain('Send for acceptance');expect(html).not.toContain('Assign task');expect(html).not.toContain('9876543');expect(html).not.toContain('company_package_grants');
 });
 test('time and costs keep independent existing reviews while new entries stop during drain',()=>{
  const render=(controls:ProjectPurchaseControls)=>projectHtml(createElement(ProjectActualsConsole,{base:'/holdings/holding',projectId:'project',isProjectOwner:true,workLogs:[time],costs:[],costSources:[],canReadCosts:true,canWriteCosts:true,canApproveCosts:true}),controls);
  const active=render(projectControls());expect(active).toContain('Submit project hours');expect(active).toContain('Submit cost allocation');expect(active).toContain('>Approve<');const draining=render(projectControls(false,true));expect(draining).not.toContain('Submit project hours');expect(draining).not.toContain('Submit cost allocation');expect(draining).toContain('>Approve<');const retained=render(projectControls(false,false));expect(retained).toContain('30 minutes');expect(retained).not.toContain('>Approve<');
 });
});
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

describe('Projects-only server presentation',()=>{
 test('does not invoke private cost readers on Actuals, WBS or Handoff without cost history',async()=>{
  const controls=projectControls(true,true,false),queries={projectPurchases:async()=>controls,getProject:async()=>project,listTasks:async()=>[],listProjectMilestones:async()=>[milestone],listProjectWorkLogs:async()=>[time],projectMemberIds:async()=>({results:[{user_id:'member'}]})};projectPageReads.presentation.mockResolvedValue({actor,queries,base:'/holdings/holding',options:{people:[staff],levels:[],departments:[]}});projectPageReads.graph.mockResolvedValue({...graphForUi(),canReadCosts:false,totals:{approvedMinutes:30,costByCurrency:{}}});projectPageReads.handoffs.mockResolvedValue([]);projectPageReads.costs.mockClear();projectPageReads.sources.mockClear();
  for(const view of ['actuals','structure','handoff']){const result=await ProjectDetailPage({params:Promise.resolve({holdingSlug:'holding',id:'project'}),searchParams:Promise.resolve({view})});expect(result).toBeTruthy();}
  expect(projectPageReads.costs).not.toHaveBeenCalled();expect(projectPageReads.sources).not.toHaveBeenCalled();
 });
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

function projectClient<Props>(node:ReactNode,type:ReactElement['type']):ReactElement<Props>|undefined{
 if(Array.isArray(node)){for(const child of node){const found=projectClient<Props>(child,type);if(found)return found;}return;}
 if(isValidElement<Props>(node)&&node.type===type)return node;
 return isValidElement<{children?:ReactNode}>(node)?projectClient<Props>(node.props.children,type):undefined;
}
function privateWorkerOptions(){return {people:[{...staff,person_id:'private-person-source',engagement_id:'private-engagement-source',engagement_version:73,manager_person_id:'private-manager-source',position_id:'private-position-source',self_service_top_level:true,department_id:'public-department',level_id:'public-level',level_name:'Engineer'}],
 levels:[{id:'public-level',name:'Engineer',rank:4,code:'private-level-code',active:1,version:91,level_number:6}],departments:[{id:'public-department',display_name:'Engineering',person_id:'private-department-head',version:19,head_name:'Private department head'}],canManage:true};}
const memberPickerDisplay={people:[{user_id:'owner',legal_name:'Owner',department_id:'public-department',level_id:'public-level',level_name:'Engineer'}],levels:[{id:'public-level',name:'Engineer',rank:4}],departments:[{id:'public-department',display_name:'Engineering'}]};
function projectDisplayFixture(){
 const options=privateWorkerOptions(),queries={projectPurchases:async()=>projectControls(),getProject:async()=>project,listTasks:async()=>[],listProjectMilestones:async()=>[milestone],listProjectWorkLogs:async()=>[],projectMemberIds:async()=>({results:[{user_id:'owner'}]})};
 projectPageReads.presentation.mockResolvedValue({actor,queries,base:'/holdings/holding',options,projects:[project],staff:options.people[0]});projectPageReads.graph.mockResolvedValue({...graphForUi(),canReadCosts:false,totals:{approvedMinutes:30,costByCurrency:{}}});projectPageReads.handoffs.mockResolvedValue([]);return options;
}
describe('Project worker display boundaries',()=>{
 test('passes only membership display and original filter fields from the actual Projects collection into its Client editor',async()=>{
  const source=projectDisplayFixture(),before=structuredClone(source),page=await ProjectCollectionPage({params:Promise.resolve({holdingSlug:'holding'}),searchParams:Promise.resolve({})}),editor=projectClient<ComponentProps<typeof ProjectEditor>>(page,ProjectEditor);
  expect(editor).toBeDefined();expect(editor!.props.options).toEqual(memberPickerDisplay);expect(editor!.props.options.people[0]).not.toBe(source.people[0]);expect(source).toEqual(before);
 });
 test('projects the actual detail membership editor without native HR, department-head or level revision snapshots',async()=>{
  const source=projectDisplayFixture(),page=await ProjectDetailPage({params:Promise.resolve({holdingSlug:'holding',id:'project'}),searchParams:Promise.resolve({view:'overview'})}),editor=projectClient<ComponentProps<typeof LoadedProjectEditor>>(page,LoadedProjectEditor);
  expect(editor).toBeDefined();expect(editor!.props.options).toEqual(memberPickerDisplay);expect(editor!.props.members).toEqual(['owner']);expect(editor!.props.project).toEqual(project);
  const encoded=JSON.stringify(editor!.props.options);for(const value of ['private-person-source','private-engagement-source','private-manager-source','private-position-source','private-department-head','private-level-code','self_service_top_level','engagement_version','canManage'])expect(encoded).not.toContain(value);
  expect(source.people[0].engagement_version).toBe(73);expect(source.departments[0].person_id).toBe('private-department-head');
 });
 test.each(['structure','handoff'] as const)('sends only worker account and display name to actual %s Client consoles',async view=>{
  projectDisplayFixture();const page=await ProjectDetailPage({params:Promise.resolve({holdingSlug:'holding',id:'project'}),searchParams:Promise.resolve({view})}),console=projectClient<ComponentProps<typeof LoadedProjectStructureConsole>>(page,LoadedProjectStructureConsole);
  expect(console).toBeDefined();expect(console!.props.people).toEqual([{user_id:'owner',legal_name:'Owner'}]);expect(Object.keys(console!.props.people[0]).sort()).toEqual(['legal_name','user_id']);
  if(view==='structure'){const milestones=projectClient<ComponentProps<typeof LoadedProjectMilestoneConsole>>(page,LoadedProjectMilestoneConsole);expect(milestones).toBeDefined();expect(milestones!.props.people).toEqual([{user_id:'owner',legal_name:'Owner'}]);}
 });
 test('retains the original department level and staff labels in actual picker SSR using only the minimal membership props',async()=>{
  projectDisplayFixture();const page=await ProjectCollectionPage({params:Promise.resolve({holdingSlug:'holding'}),searchParams:Promise.resolve({})}),editor=projectClient<ComponentProps<typeof ProjectEditor>>(page,ProjectEditor);
  expect(editor).toBeDefined();const html=renderToStaticMarkup(createElement(StaffPicker,{appearance:'standard',label:'Add company member',value:'owner',onChange:()=>{},options:editor!.props.options,required:false}));
  for(const label of ['Department filter','Level filter','All departments','All levels','Engineering','Engineer · rank 4','Owner · Engineer','public-department','public-level'])expect(html).toContain(label);
  for(const value of ['private-person-source','private-manager-source','private-department-head','private-level-code','private-position-source'])expect(html).not.toContain(value);
 });
});


// Project worker startup: real React SSR, original strict inputs, actual request
// handlers and native Response bodies through explicit request/UI ports.
import {ProjectWorkerStartup,ProjectWorkerFields,projectWorkerPrepareBody,projectWorkerPlacementBody} from '@erpx/projects-ui/components/worker-startup';
import {createProjectWorkerCommands,readProjectWorkerAccounts,previewProjectWorker,validProjectWorkerView,type ProjectWorkerSource} from '@erpx/projects-ui/lib/worker-startup-command';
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
test.each(['en','th'] as const)('Project worker initial SSR uses current %s preferences, filtered Account choices and no mount GET',language=>{
 const network=vi.fn();vi.stubGlobal('fetch',network);const state={key:'e'.repeat(64),preference:{language,appearance:'system' as const,version:1},revision:0,pending:false,error:''},html=renderToStaticMarkup(createElement(AccountPreferencesContext.Provider,{value:state},createElement(ProjectWorkerStartup,{base:workerBase,initial:workerView(),initialAccounts:workerAccounts})));expect(html).toContain(language==='en'?'Prepare a Project worker':'เตรียมผู้ปฏิบัติงานโครงการ');expect(html).toContain('member@example.test');expect(html).toContain('Actual Company member');expect(html).toContain('value="actual-company-account"');expect(html).not.toContain('name="accountId"');expect(html).not.toContain('/people/lifecycle');expect(network).not.toHaveBeenCalled();
});
test('Project worker ordinary Project actor sees honest HR/organization handoff without stale Account or mutation controls',()=>{
 const unavailable:ProjectWorkerStartupView={...workerView(),available:false,schemaAvailable:false,contextKey:null,account:null,person:null,engagement:null,placement:null,readiness:'authority-required',canPrepare:false,canLink:false,canPreviewPlacement:false,canSubmitPlacement:false,canCancelPlacement:false,branches:[],departments:[],levels:[],positions:[],managers:[]},html=renderToStaticMarkup(createElement(ProjectWorkerStartup,{base:workerBase,initial:unavailable,initialAccounts:workerAccounts}));expect(validProjectWorkerView(unavailable,'company')).toBe(true);expect(html).toContain('current Company HR and organization administrator');expect(html).not.toContain('member@example.test');expect(html).not.toContain('Prepare employee profile</button>');expect(html).not.toContain('Eligible account');expect(validProjectWorkerView({...unavailable,account:workerView().account},'company')).toBe(false);
});
test('Project worker actual profile/link/placement payloads preserve original employee fields and explicitly refuse automatic pay or leave acceptance',()=>{
 const seed=workerView(),create=projectWorkerPrepareBody('create',workerFields,seed);expect(projectWorkerPrepareSchema.safeParse(create).success).toBe(true);expect(create).toMatchObject({mode:'create',accountId:'actual-company-account',expectedVersion:0,input:{email:'member@example.test',workerType:'employee',acceptRecommendedPay:false,acceptRecommendedLeave:false}});expect(create).not.toHaveProperty('input.linkedMemberUserId');expect(projectWorkerPrepareSchema.safeParse({...create,input:{...('input'in create?create.input:{}),acceptRecommendedPay:true}}).success).toBe(false);
 const existing=savedWorker('actual-person'),link=projectWorkerPrepareBody('link',{reason:'Explicitly reviewed original employee'},existing);expect(link).toEqual({mode:'link',accountId:'actual-company-account',personId:'actual-person',expectedVersion:1,expectedEngagementVersion:1,contextKey:existing.contextKey,reason:'Explicitly reviewed original employee'});expect(projectWorkerPrepareSchema.safeParse(link).success).toBe(true);const placement=projectWorkerPlacementBody({positionId:'position',managerPersonId:'manager',effectiveLocal:'2026-10-18T09:00',timezone:'Asia/Bangkok',reason:'HR reviewed effective position'},existing);expect(projectWorkerPlacementSchema.safeParse(placement).success).toBe(true);expect(placement).not.toHaveProperty('acceptRecommendedPay');expect(placement).not.toHaveProperty('packageId');expect(()=>projectWorkerPlacementBody({effectiveLocal:'2026-03-08T02:30',timezone:'America/New_York'},existing)).toThrow('valid, unambiguous');
 const fields=renderToStaticMarkup(createElement(ProjectWorkerFields,{mode:'create',fields:{},view:seed,change:()=>{}}));expect(fields).toContain('Actual Company Branch');expect(fields).toContain('Actual manager');expect(fields).not.toContain('name="payGroupId"');expect(fields).not.toContain('acceptRecommendedLeave');
});
test.each(['revision','stale','removed','Company'] as const)('Project worker original JSON late %s retains exact first key/body/completion until source-correct replay',async change=>{
 const b=workerBrowser(),seed=workerView(),original=workerSource(seed);let current={...original},edit='original',started!:()=>void,release!:()=>void;const decoding=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;}),form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement,calls:{key:string;body:BodyInit|null|undefined}[]=[];class OriginalBody extends Response{override async json(){started();await pause;return super.json();}}
 vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{if(init?.method!=='POST')return Response.json({data:savedWorker(`person-${calls[0].key}`)});const key=new Headers(init.headers).get('Idempotency-Key')!;calls.push({key,body:init.body});return calls.length===1?new OriginalBody(JSON.stringify({data:{id:`person-${key}`,version:1}})):Response.json({data:{id:`person-${key}`,version:1}});});const commands=createProjectWorkerCommands(()=>current),pending=commands.submit({kind:'prepare',body:projectWorkerPrepareBody('create',workerFields,seed)},{form,formEditVersion:'original'});await decoding;edit='newer';if(change==='revision')b.node.dataset.workRevision='2';else if(change==='stale')b.node.dataset.workStale='true';else if(change==='removed')b.remove();else current={...original,companyId:'other-company'};release();await expect(pending).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(commands.pending()).toBe(true);expect(b.events).toEqual([]);b.node.dataset.workRevision='1';b.node.dataset.workStale='false';b.restore();current={...original};const outcome=await commands.retry();expect(outcome.unchanged()).toBe(false);expect(calls[1]).toEqual(calls[0]);expect(outcome.acknowledge()).toBe(true);expect(outcome.acknowledge()).toBe(false);expect(b.events[0].detail).toMatchObject({form,formEditVersion:'original'});
});
test.each([false,true])('Project worker known first rollback releases only a never-unknown request (prior unknown %s)',async unknown=>{
 workerBrowser();const seed=workerView(),commands=createProjectWorkerCommands(()=>workerSource(seed)),keys:string[]=[];vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{keys.push(new Headers(init?.headers).get('Idempotency-Key')!);if(unknown&&keys.length===1)throw Error('Original result lost');return Response.json({error:{message:'Original owner rolled back stale source'}},{status:409});});const request={kind:'prepare' as const,body:projectWorkerPrepareBody('create',workerFields,seed)};if(unknown)await expect(commands.submit(request)).rejects.toThrow('lost');await expect(unknown?commands.retry():commands.submit(request)).rejects.toThrow('rolled back');expect(commands.pending()).toBe(unknown);expect(new Set(keys).size).toBe(1);
});
test('Project worker lost create can replay after its own RSC version appears, retains unknown read and never recaptures a later form',async()=>{
 const b=workerBrowser(),seed=workerView();let current=workerSource(seed),knownId='',fail=true;const keys:string[]=[],commands=createProjectWorkerCommands(()=>current);vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{if(init?.method!=='POST')return fail?Response.json({error:{message:'Owner read interrupted'}},{status:503}):Response.json({data:savedWorker(knownId)});const key=new Headers(init.headers).get('Idempotency-Key')!;keys.push(key);knownId=`person-${key}`;return Response.json({data:{id:knownId,version:1}});});const request={kind:'prepare' as const,body:projectWorkerPrepareBody('create',workerFields,seed)};await expect(commands.submit(request)).rejects.toThrow('interrupted');expect(commands.applied()).toBe(true);current=workerSource(savedWorker(knownId));fail=false;const result=await commands.retry();expect(result.acknowledge()).toBe(true);expect(new Set(keys).size).toBe(1);expect(b.events.map(event=>event.type)).toEqual(['erpx:work-changed']);
});
test('Project worker filtered Account read and keyless placement preview publish only after original JSON and live Work context',async()=>{
 const b=workerBrowser(),current=workerSource(savedWorker('person')),calls:{url:string;init?:RequestInit}[]=[];vi.stubGlobal('fetch',async(url:RequestInfo|URL,init?:RequestInit)=>{calls.push({url:String(url),init});return Response.json({data:String(url).includes('/accounts')?workerAccounts:{token:'c'.repeat(64),ready:true,blockers:[]}});});expect(await readProjectWorkerAccounts(()=>current,'member')).toEqual(workerAccounts);expect(calls[0].url).toBe('/api/v1/holdings/acme/people/project-worker-startup/accounts?query=member');const body=projectWorkerPlacementBody({positionId:'position',effectiveLocal:'2026-10-18T09:00',timezone:'Asia/Bangkok',reason:'Reviewed future position'},savedWorker('person'));expect(await previewProjectWorker(()=>current,'person',body)).toMatchObject({ready:true});expect(new Headers(calls[1].init?.headers).has('Idempotency-Key')).toBe(false);expect(b.events).toEqual([]);
 let started!:()=>void,release!:()=>void;const startedJSON=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;});class OriginalBody extends Response{override async json(){started();await pause;return super.json();}}vi.stubGlobal('fetch',async()=>new OriginalBody(JSON.stringify({data:{token:'c'.repeat(64),ready:true,blockers:[]}})));const pending=previewProjectWorker(()=>current,'person',body);await startedJSON;b.node.dataset.workStale='true';release();await expect(pending).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});
});
test('Project worker original cancellation receipt accepts no invented version and keeps its exact case/key through a malformed acknowledgement',async()=>{
 const b=workerBrowser(),seed=savedWorker('person');seed.placement={id:'actual-case',status:'scheduled',version:3,effectiveAt:Date.parse('2026-10-18T02:00Z')};seed.canCancelPlacement=true;const commands=createProjectWorkerCommands(()=>workerSource(seed)),keys:string[]=[];vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{if(init?.method!=='POST')return Response.json({data:{...seed,placement:{...seed.placement,status:'cancelled'}}});keys.push(new Headers(init.headers).get('Idempotency-Key')!);return Response.json({data:{id:keys.length===1?'other-case':'actual-case',status:'cancelled'}});});await expect(commands.submit({kind:'cancel',personId:'person',caseId:'actual-case',body:{expectedVersion:3}})).rejects.toThrow('acknowledgement is incomplete');expect(b.events).toEqual([]);const result=await commands.retry();expect(result.receipt).toEqual({id:'actual-case',status:'cancelled'});expect(result.acknowledge()).toBe(true);expect(new Set(keys).size).toBe(1);
});
async function actualWorkerSubmit(name='submit'){const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),source=await readFile(new URL("../../../modules/projects/ui/src/components/worker-startup.tsx",import.meta.url),'utf8'),file=ts.createSourceFile('actual-worker-startup.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),found:import('typescript').FunctionDeclaration[]=[];const visit=(node:import('typescript').Node)=>{if(ts.isFunctionDeclaration(node)&&node.name?.text===name)found.push(node);ts.forEachChild(node,visit);};visit(file);expect(found).toHaveLength(1);return ts.transpileModule(found[0].getText(file),{compilerOptions:{esModuleInterop: false, target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText;}
test('Project worker actual drawer submit retries original body despite invalid newer entries and retains saved link without clearing the draft',async()=>{
 const b=workerBrowser(),seed=workerView(),source=workerSource(seed),commands={current:createProjectWorkerCommands(()=>source)},fields={...workerFields},revision={current:0},state:Record<string,unknown[]>={},set=(name:string)=>(v:unknown)=>{(state[name]??=[]).push(v);};let edit='original';const form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement,calls:{key:string;body:BodyInit|null|undefined}[]=[],router={refresh:vi.fn()},code=await actualWorkerSubmit(),ports={inFlight:{current:false},setBusy:set('busy'),setError:set('error'),revision,allowed:true,mode:'create',fields,effective:{base:workerBase,view:seed},preview:null,projectWorkerPrepareBody,projectWorkerPlacementBody,commands,setRefreshed:set('refreshed'),setUncertain:set('uncertain'),setNotice:set('notice'),setEdited:set('edited'),setFields:set('fields'),setMode:set('mode'),setPreview:set('preview'),owner:(value:ProjectWorkerSource)=>JSON.stringify([value.base,value.companyId,value.accountId,value.personId]),sourceOf:(_base:string,view:ProjectWorkerStartupView)=>workerSource(view),base:workerBase,initial:seed,router,t:(_thai:string,en:string)=>en},submit=new Function(...Object.keys(ports),`${code}\nreturn submit;`)(...Object.values(ports)) as (form:HTMLFormElement,retry?:boolean)=>Promise<void>;
 vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{if(init?.method!=='POST')return Response.json({data:savedWorker(`person-${calls[0].key}`)});const key=new Headers(init.headers).get('Idempotency-Key')!;calls.push({key,body:init.body});if(calls.length===1)throw Error('Original response lost');return Response.json({data:{id:`person-${key}`,version:1}});});await submit(form);fields.employmentType='invalid newer unsent entry';edit='newer';revision.current++;await submit(form,true);expect(calls[1]).toEqual(calls[0]);expect(state.fields).toBeUndefined();expect(state.edited).toBeUndefined();expect(state.mode).toBeUndefined();expect(state.notice.at(-1)).toMatchObject({personId:`person-${calls[0].key}`,text:'The original request was saved. Your newer draft remains.'});expect(router.refresh).not.toHaveBeenCalled();expect(b.events[0].detail).toMatchObject({form,formEditVersion:'original'});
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

test('Project worker actual Account reselection does not carry the previous Account Person into a different worker',async()=>{
 workerBrowser();const view=savedWorker('old-person'),current=workerSource(view),source={current},calls:string[]=[],state:Record<string,unknown[]>={},set=(name:string)=>(value:unknown)=>{(state[name]??=[]).push(value);},next={...workerView(),account:{id:'different-account',name:'Different actual Company member',email:'different@example.test'}},code=await actualWorkerSubmit('review'),ports={inFlight:{current:false},dirty:false,commands:{current:{pending:()=>false}},readId:{current:0},setReading:set('reading'),setError:set('error'),view,accountId:'different-account',accounts:[next.account],readProjectWorker:async(get:()=>ProjectWorkerSource|null,selection:unknown)=>{calls.push(JSON.stringify(selection));const {readProjectWorker}=await import('@erpx/projects-ui/lib/worker-startup-command');return readProjectWorker(get,selection as {accountId?:string;personId?:string});},live:source,t:(_thai:string,en:string)=>en,setRefreshed:set('refreshed'),base:workerBase,initial:view},review=new Function(...Object.keys(ports),`${code}
return review;`)(...Object.values(ports)) as (reload?:boolean)=>Promise<void>;
 vi.stubGlobal('fetch',async(url:RequestInfo|URL)=>{expect(String(url)).toBe('/api/v1/holdings/acme/people/project-worker-startup?accountId=different-account');return Response.json({data:next});});await review();expect(calls).toEqual([JSON.stringify({accountId:'different-account'})]);expect(state.refreshed?.at(-1)).toMatchObject({view:next});
});


test.each(['en','th'] as const)('Projects worker explicit Person picker renders actual %s names instead of requiring a native ID',language=>{
 const network=vi.fn();vi.stubGlobal('fetch',network);const preference={key:'e'.repeat(64),preference:{language,appearance:'system' as const,version:1},revision:0,pending:false,error:''},people={companyId:'company',people:[{id:'unlinked-native-person',legalName:'Actual unlinked employee',version:7,engagementId:'actual-native-engagement',engagementVersion:4}]},html=renderToStaticMarkup(createElement(AccountPreferencesContext.Provider,{value:preference},createElement(ProjectWorkerStartup,{base:workerBase,initial:workerView(),initialAccounts:workerAccounts,initialPeople:people})));expect(html).toContain(language==='en'?'Existing employee profile':'ประวัติพนักงานเดิม');expect(html).toContain('Actual unlinked employee');expect(html).toContain('value="unlinked-native-person"');expect(html).not.toContain('name="personId"');expect(network).not.toHaveBeenCalled();
});


import {readProjectWorkerPeople,validProjectWorkerPeople} from '@erpx/projects-ui/lib/worker-startup-command';
import {projectWorkerPeopleSchema} from '@erpx/people-payroll-server/domain/project-worker-startup';
const unlinkedWorkerPeople={companyId:'company',people:[{id:'unlinked-native-person',legalName:'Actual unlinked employee',version:7,engagementId:'actual-native-engagement',engagementVersion:4}]};
test('Projects worker ordinary role cannot see supplied Person choices or the new profile search',()=>{
 const seed:ProjectWorkerStartupView={...workerView(),available:false,contextKey:null,account:null,person:null,engagement:null,placement:null,readiness:'authority-required',canPrepare:false,canLink:false,canPreviewPlacement:false,canSubmitPlacement:false,canCancelPlacement:false,branches:[],departments:[],levels:[],positions:[],managers:[]},html=renderToStaticMarkup(createElement(ProjectWorkerStartup,{base:workerBase,initial:seed,initialAccounts:workerAccounts,initialPeople:unlinkedWorkerPeople}));expect(html).not.toContain('Actual unlinked employee');expect(html).not.toContain('Search eligible employee profiles');
});
test.each(['stale','removed'] as const)('Projects named employee picker original JSON after late %s refuses publication without events',async change=>{
 const b=workerBrowser(),current=workerSource(),calls:string[]=[];let started!:()=>void,release!:()=>void;const decoding=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;});class OriginalBody extends Response{override async json(){started();await pause;return super.json();}}vi.stubGlobal('fetch',async(url:RequestInfo|URL)=>{calls.push(String(url));return new OriginalBody(JSON.stringify({data:unlinkedWorkerPeople}));});const pending=readProjectWorkerPeople(()=>current,'Actual employee');await decoding;if(change==='stale')b.node.dataset.workStale='true';else b.remove();release();await expect(pending).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(calls).toEqual(['/api/v1/holdings/acme/people/project-worker-startup/people?query=Actual+employee']);expect(b.events).toEqual([]);expect(validProjectWorkerPeople(unlinkedWorkerPeople,'company')).toBe(true);expect(validProjectWorkerPeople(unlinkedWorkerPeople,'foreign-company')).toBe(false);expect(validProjectWorkerPeople({...unlinkedWorkerPeople,people:Array.from({length:51},()=>unlinkedWorkerPeople.people[0])},'company')).toBe(false);
});
test('Projects actual human review selects exact Account and Person then links the newly read owner versions instead of stale picker versions',async()=>{
 workerBrowser();const view=workerView(),live={current:workerSource(view)},state:Record<string,unknown[]>={},set=(name:string)=>(value:unknown)=>{(state[name]??=[]).push(value);},next=savedWorker('unlinked-native-person');next.person!.version=8;next.engagement!.version=5;next.canLink=true;next.readiness='link-required';const code=await actualWorkerSubmit('review'),ports={inFlight:{current:false},dirty:false,commands:{current:{pending:()=>false}},readId:{current:0},setReading:set('reading'),setError:set('error'),view,accountId:'actual-company-account',accounts:workerAccounts.accounts,people:unlinkedWorkerPeople.people,readProjectWorker:async(get:()=>ProjectWorkerSource|null,selection:{accountId?:string;personId?:string})=>{const {readProjectWorker}=await import('@erpx/projects-ui/lib/worker-startup-command');return readProjectWorker(get,selection);},live,t:(_thai:string,en:string)=>en,setRefreshed:set('refreshed'),base:workerBase,initial:view},review=new Function(...Object.keys(ports),`${code}
return review;`)(...Object.values(ports)) as (reload:boolean,personId:string,accountId:string)=>Promise<void>,calls:string[]=[];vi.stubGlobal('fetch',async(url:RequestInfo|URL)=>{calls.push(String(url));return Response.json({data:next});});await review(false,'unlinked-native-person','actual-company-account');expect(calls).toEqual(['/api/v1/holdings/acme/people/project-worker-startup?accountId=actual-company-account&personId=unlinked-native-person']);expect(state.refreshed?.at(-1)).toMatchObject({view:next});const linked=projectWorkerPrepareBody('link',{reason:'Explicit human selection of the original employee'},next);expect(linked).toMatchObject({mode:'link',personId:'unlinked-native-person',expectedVersion:8,expectedEngagementVersion:5,accountId:'actual-company-account'});expect(projectWorkerPrepareSchema.safeParse(linked).success).toBe(true);
 await review(false,'not-in-authorized-choices','actual-company-account');expect(calls).toHaveLength(1);
});
test('Projects actual drawer start refuses an unreviewed changed human selection despite prior creation permission',async()=>{
 const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),source=await readFile(new URL("../../../modules/projects/ui/src/components/worker-startup.tsx",import.meta.url),'utf8'),tree=ts.createSourceFile('actual-worker-start.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),found:import('typescript').FunctionDeclaration[]=[];const visit=(node:import('typescript').Node)=>{if(ts.isFunctionDeclaration(node)&&node.name?.text==='start')found.push(node);ts.forEachChild(node,visit);};visit(tree);expect(found).toHaveLength(1);const setters=vi.fn(),error=vi.fn(),ports={selectionChanged:true,setError:error,t:(_thai:string,en:string)=>en,dirty:false,busy:false,commands:{current:{pending:()=>false}},setSeed:setters,base:workerBase,view:workerView(),setMode:setters,setFields:setters,setEdited:setters,setPreview:setters,revision:{current:0}},code=ts.transpileModule(found[0].getText(tree),{compilerOptions:{esModuleInterop: false, target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText,start=new Function(...Object.keys(ports),`${code}
return start;`)(...Object.values(ports)) as (mode:string)=>void;start('create');expect(setters).not.toHaveBeenCalled();expect(error).toHaveBeenCalledWith('Review the selected Account and Person before starting this request.');
});


test('Projects retained future cancel closes original uncertainty after target membership loss and keeps newer form/first completion',async()=>{
 const b=workerBrowser(),seed=savedWorker('retained-person');seed.placement={id:'retained-case',status:'scheduled',version:3,effectiveAt:Date.parse('2026-11-01T00:00Z')};seed.canCancelPlacement=true;let edit='original';const form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement,current=workerSource(seed),commands=createProjectWorkerCommands(()=>current),calls:{key:string;body:BodyInit|null|undefined}[]=[],reads:string[]=[],retained={...seed,placement:{...seed.placement,status:'cancelled',version:4},canCancelPlacement:false,canPreviewPlacement:false,canSubmitPlacement:false};
 vi.stubGlobal('fetch',async(url:RequestInfo|URL,init?:RequestInit)=>{if(init?.method==='POST'){calls.push({key:new Headers(init.headers).get('Idempotency-Key')!,body:init.body});if(calls.length===1)throw Error('Original cancellation response lost');return Response.json({data:{id:'retained-case',status:'cancelled'}});}reads.push(String(url));const selected=new URL(String(url),'https://projects.example.test');return Response.json({data:selected.searchParams.has('accountId')?{...seed,account:null,person:null,engagement:null,placement:null,contextKey:null,canCancelPlacement:false,canPreviewPlacement:false,canSubmitPlacement:false,readiness:'account-required'}:retained});});
 await expect(commands.submit({kind:'cancel',personId:'retained-person',caseId:'retained-case',body:{expectedVersion:3}},{form,formEditVersion:'original'})).rejects.toThrow('lost');edit='newer';const result=await commands.retry();expect(result.view.account?.id).toBe('actual-company-account');expect(result.unchanged()).toBe(false);expect(result.acknowledge()).toBe(true);expect(commands.pending()).toBe(false);expect(calls[1]).toEqual(calls[0]);expect(reads).toEqual(['/api/v1/holdings/acme/people/project-worker-startup?personId=retained-person']);expect(b.events[0].detail).toMatchObject({form,formEditVersion:'original'});
});
test('Projects actual retained-person Refresh ignores membership selector while preserving a newer unreviewed human choice',async()=>{
 workerBrowser();const view=savedWorker('retained-person'),live={current:workerSource(view)},state:Record<string,unknown[]>={},set=(name:string)=>(value:unknown)=>{(state[name]??=[]).push(value);},choice=vi.fn(),code=await actualWorkerSubmit('review'),ports={inFlight:{current:false},dirty:false,commands:{current:{pending:()=>false}},readId:{current:0},setReading:set('reading'),setError:set('error'),view,accountId:'newer-unreviewed-account',accounts:[],people:[],setAccountId:choice,setPersonId:choice,readProjectWorker:async(get:()=>ProjectWorkerSource|null,selection:{accountId?:string;personId?:string})=>{const {readProjectWorker}=await import('@erpx/projects-ui/lib/worker-startup-command');return readProjectWorker(get,selection);},live,t:(_thai:string,en:string)=>en,setRefreshed:set('refreshed'),base:workerBase,initial:view},review=new Function(...Object.keys(ports),`${code}
return review;`)(...Object.values(ports)) as (reload:boolean,personId:string,accountId:string)=>Promise<void>,reads:string[]=[];
 vi.stubGlobal('fetch',async(url:RequestInfo|URL)=>{reads.push(String(url));const selected=new URL(String(url),'https://projects.example.test');return Response.json({data:selected.searchParams.has('accountId')?{...view,account:null,person:null,engagement:null,contextKey:null,readiness:'account-required'}:view});});await review(true,'newer-unreviewed-person','newer-unreviewed-account');expect(reads).toEqual(['/api/v1/holdings/acme/people/project-worker-startup?personId=retained-person']);expect(state.refreshed?.at(-1)).toMatchObject({view});expect(choice).not.toHaveBeenCalled();
});
test('Projects retained history refresh still refuses a different Account for the captured worker and preserves the original request',async()=>{
 const b=workerBrowser(),seed=savedWorker('retained-person');seed.placement={id:'retained-case',status:'scheduled',version:1,effectiveAt:Date.parse('2026-11-01T00:00Z')};const commands=createProjectWorkerCommands(()=>workerSource(seed));vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>Response.json({data:init?.method==='POST'?{id:'retained-case',status:'cancelled'}:{...seed,account:{id:'foreign-account',name:'Other account',email:'other@example.test'}}}));await expect(commands.submit({kind:'cancel',personId:'retained-person',caseId:'retained-case',body:{expectedVersion:1}})).rejects.toThrow();expect(commands.pending()).toBe(true);expect(b.events).toEqual([]);
});

async function actualProjectWorkerHandoffPage(current:WorkContext,source:WorkContext=actor,ownerAvailable=true,hasStaff=false){
 const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),text=await readFile(new URL("../../../platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/projects/screen.tsx",import.meta.url),'utf8'),tree=ts.createSourceFile('actual-project-handoff.tsx',text,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),fn=tree.statements.find(node=>ts.isFunctionDeclaration(node)&&node.name?.text==='Projects');expect(fn).toBeDefined();
 const code=ts.transpileModule(fn!.getText(tree),{compilerOptions:{esModuleInterop: false, target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.React,jsxFactory:'createElement'}}).outputText,
  {SectionWorkspace}=await import('@erpx/platform-workplace/components/section-workspace'),{RecordLink}=await import('@erpx/records-ui/components/record-link'),{ListFilters}=await import('@erpx/platform-ui/components/list-filters'),{default:WorkspaceLink}=await import('@erpx/platform-workplace/components/workspace-link'),{canonicalUiHref}=await import('@erpx/work-projection-ui/lib/destination-registry'),{projectPurchased}=await import('@erpx/projects-ui/lib/purchase-controls'),{projectMemberPickerOptions}=await import('@erpx/projects-ui/lib/worker-display'),{hasPermission}=await import('@erpx/identity-access-ui/lib/permissions'),{routeContextHref}=await import('@erpx/platform-shared-ui/lib/route-context'),{workspaceSearchContext}=await import('@erpx/work-projection-ui/lib/section-workspaces');
 const reads:{scope:string[];owner:{actor:WorkContext;selection:unknown}[];purchases:number}={scope:[],owner:[],purchases:0},ports={createElement,ProjectPurchaseProvider,SectionWorkspace,Link:RecordLink,ListFilters,ProjectEditor,WorkspaceLink,canonicalUiHref,projectPurchased,projectMemberPickerOptions,hasPermission,routeContextHref,workspaceSearchContext,
  staffPresentationQueries:async(slug:string)=>{expect(slug).toBe('holding');return {actor:source,base:'/holdings/holding',projects:[project],staff:hasStaff?staff:null,options:privateWorkerOptions(),queries:{projectPurchases:async()=>{reads.purchases++;return projectControls();}}};},
  requireWorkContext:async(slug:string)=>{reads.scope.push(slug);return current;},projectWorkerStartupWorkspace:async(owner:WorkContext,selection:unknown)=>{reads.owner.push({actor:owner,selection});return {companyId:owner.companyId,available:ownerAvailable};}};
 const Page=new Function(...Object.keys(ports),`const exports={};${code}\nreturn Projects;`)(...Object.values(ports)) as (props:{params:Promise<{holdingSlug:string}>;searchParams:Promise<Record<string,string>>})=>Promise<ReactElement>,page=await Page({params:Promise.resolve({holdingSlug:'holding'}),searchParams:Promise.resolve({})});return {page,reads,WorkspaceLink};
}
const projectHrActor:WorkContext={...actor,role:'hr_admin',modules:[]};
describe('Actual Projects collection worker-startup handoff',()=>{
 test('unlinked Company HR gets the named worker setup link from a current owner read while the Project editor stays absent',async()=>{
  const f=await actualProjectWorkerHandoffPage(projectHrActor),link=projectClient<ComponentProps<typeof f.WorkspaceLink>>(f.page,f.WorkspaceLink);expect(link).toBeDefined();expect(link!.props.href).toBe('/holdings/holding/projects-routines/projects/settings/workers');
  const html=renderToStaticMarkup(link!);expect(html).toContain('Prepare a Project worker');expect(html).toContain('/holdings/holding/projects-routines/projects/settings/workers');expect(projectClient(f.page,ProjectEditor)).toBeUndefined();expect(f.reads).toEqual({scope:['holding'],owner:[{actor:projectHrActor,selection:{}}],purchases:1});
 });
 test.each(['ordinary','branch','department','beta'] as const)('does not discover worker setup for an unlinked %s actor',async kind=>{
  let current:WorkContext=projectHrActor;if(kind==='ordinary')current={...actor,role:'project_manager',modules:['projects']};else if(kind==='beta')current={...projectHrActor,beta:true};else if(kind==='branch')current={...projectHrActor,branchId:'branch',scope:{...actor.scope,kind:'branch',branchId:'branch',branchSlug:'branch',branchName:'Branch'},assignmentScope:'branch'};else current={...projectHrActor,branchId:'branch',departmentId:'department',scope:{...actor.scope,kind:'department',branchId:'branch',branchSlug:'branch',branchName:'Branch',departmentId:'department',departmentSlug:'department',departmentName:'Department'},assignmentScope:'department'};
  const f=await actualProjectWorkerHandoffPage(current);expect(projectClient(f.page,f.WorkspaceLink)).toBeUndefined();expect(projectClient(f.page,ProjectEditor)).toBeUndefined();expect(f.reads.owner).toEqual([]);expect(f.reads.purchases).toBe(1);
 });
 test('withholds the handoff when fresh owner purchase or current source availability refuses it',async()=>{const f=await actualProjectWorkerHandoffPage(projectHrActor,actor,false);expect(projectClient(f.page,f.WorkspaceLink)).toBeUndefined();expect(f.reads.owner).toEqual([{actor:projectHrActor,selection:{}}]);});
 test('does not bind a prior Company list to a different current Company worker reader',async()=>{const f=await actualProjectWorkerHandoffPage({...projectHrActor,companyId:'other-company'});expect(projectClient(f.page,f.WorkspaceLink)).toBeUndefined();expect(f.reads.owner).toEqual([]);});
 test('preserves the original active Staff Project editor without issuing the worker preparation reader',async()=>{const f=await actualProjectWorkerHandoffPage(projectHrActor,actor,true,true);expect(projectClient(f.page,ProjectEditor)).toBeDefined();expect(projectClient(f.page,f.WorkspaceLink)).toBeUndefined();expect(f.reads.scope).toEqual([]);expect(f.reads.owner).toEqual([]);expect(f.reads.purchases).toBe(1);});
});


// The real WBS presenter retains specialized graph geometry while its actual
// controls and long handoff editor use the ordinary product foundation.
import * as wbsFoundation from '@erpx/platform-ui/components/foundation';
import {FormDisclosure as WbsDisclosure} from '@erpx/platform-ui/components/form-disclosure';
import {RecordLink as WbsRecordLink} from '@erpx/records-ui/components/record-link';
import {TimeText as WbsTimeText} from '@erpx/people-payroll-ui/components/time/time-preference-context';
import {minorToDecimal as wbsMinorToDecimal} from '@erpx/finance-ui/lib/finance-money';
import {canonicalUiHref as wbsCanonical} from '@erpx/work-projection-ui/lib/destination-registry';
import {projectPurchased as wbsPurchased,projectStructurePurchased as wbsStructurePurchased} from '@erpx/projects-ui/lib/purchase-controls';
function wbsGraph():ProjectGraph {
 const graph=graphForUi();return {...graph,packages:[graph.packages[0],{...graph.packages[0],id:'nested-package',title:'Nested delivery',wbs:'1.1',depth:2,parent_milestone_id:'milestone',tasks:[],depends_on_ids:['milestone'],depends_on_titles:['Delivery']}],tasks:[...graph.tasks,{...graph.tasks[0],id:'unassigned-task',title:'Unassigned reviewed task',version:7,milestone_id:null,binding_version:null}],edges:[{from:'milestone',to:'nested-package',kind:'contains'},{from:'milestone',to:'nested-package',kind:'requires'}]};
}
function wbsNodes(value:ReactNode,result:ReactElement<Record<string,unknown>>[]=[]):ReactElement<Record<string,unknown>>[]{
 if(Array.isArray(value)){for(const node of value)wbsNodes(node,result);return result;}if(isValidElement<Record<string,unknown>>(value)){result.push(value);wbsNodes(value.props.children as ReactNode,result);}return result;
}
function wbsField(tree:ReactNode,label:string){const field=wbsNodes(tree).find(node=>node.type===wbsFoundation.Field&&Array.isArray(node.props.children)&&node.props.children.includes(label));if(!field)throw Error('The actual WBS field is missing: '+label);return field;}
async function mountedWbs(initial:ComponentProps<typeof ProjectStructureConsole>,purchases=projectControls()){
 const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),path='modules/projects/ui/src/components/project-structure-console.tsx',text=await readFile(new URL('../../../'+path,import.meta.url),'utf8'),source=ts.createSourceFile('actual-standard-wbs.tsx',text,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),statements=source.statements.filter(node=>ts.isFunctionDeclaration(node)&&(node.name?.text==='costs'||node.name?.text==='ProjectStructureConsole'));
 const code=ts.transpileModule(statements.map(node=>node.getText(source)).join('\n'),{compilerOptions:{esModuleInterop: false, module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022,jsx:ts.JsxEmit.React,jsxFactory:'createElement'}}).outputText,values:unknown[]=[];let cursor=0,props=initial;
 const useState=(initial:unknown)=>{const at=cursor++;if(!(at in values))values[at]=typeof initial==='function'?initial():initial;return [values[at],(value:unknown)=>{values[at]=typeof value==='function'?value(values[at]):value;}];},useRef=(initial:unknown)=>{const [ref]=useState(()=>({current:initial}));return ref;},send=vi.fn(async()=>({id:'project',version:5})),ports={createElement,useState,useRef,...wbsFoundation,Link:WbsRecordLink,TimeText:WbsTimeText,minorToDecimal:wbsMinorToDecimal,canonicalUiHref:wbsCanonical,FormDisclosure:WbsDisclosure,styles:new Proxy({}, {get:(_target,name)=>String(name)}),projectPurchased:wbsPurchased,projectStructurePurchased:wbsStructurePurchased,useProjectPurchases:()=>purchases,useProjectCommand:()=>({send,busy:false,error:''}),useProjectStructureCommand:()=>({send,busy:false,error:'',pending:false,pendingAction:null,retry:async()=>null,notice:''}),ProjectStructureRecovery:()=>null};
 const owner=new Function(...Object.keys(ports),`const exports={};${code}\nreturn ProjectStructureConsole;`)(...Object.values(ports)) as (props:ComponentProps<typeof ProjectStructureConsole>)=>ReactElement<Record<string,unknown>>;
 return {send,render:()=>{cursor=0;return owner(props);},props:(next:ComponentProps<typeof ProjectStructureConsole>)=>{props=next;}};
}
test('the actual standard WBS preserves full deep hierarchy geometry and keyboard scroll while Projects-only history hides private costs',()=>{
 const graph=wbsGraph(),read=vi.fn(()=>{throw Error('SSR must use the supplied owner snapshot');});vi.stubGlobal('fetch',read);const html=projectHtml(createElement(ProjectStructureConsole,{base:'/holdings/holding',graph,handoffs:[],actorId:'owner',people:[staff],members:['member'],workLogs:[],costAllocations:[],canWriteCosts:true,section:'structure'}),projectControls(false,true,false));
 expect(html).toContain('data-slot="panel" data-appearance="standard"');expect(html).not.toContain('class="card content-stack"');expect(html).toContain('tabindex="0" role="region" aria-label="Scrollable work package hierarchy"');expect(html).toContain('viewBox="0 0 800 200" width="800" height="200"');expect(html).toContain('d="M142.5,80 L632.5,110"');expect(html).toContain('stroke-dasharray="5 4"');expect(html).toContain('x="520" y="110" width="225" height="60" rx="8"');expect(html).toContain('1.1 · Nested delivery');expect(html).toContain('/holdings/holding/projects-routines/tasks/task');expect(html).toContain('ui-standard-control');expect(html).not.toContain('9876543');expect(read).not.toHaveBeenCalled();
});
test('the actual standard WBS selection submits unchanged native task and approved-time source versions without a mount query',async()=>{
 const graph=wbsGraph(),approved={...time,state:'approved' as const,version:9},props:ComponentProps<typeof ProjectStructureConsole>={base:'/holdings/holding',graph,handoffs:[],actorId:'owner',people:[staff],members:['member'],workLogs:[approved],costAllocations:[],canWriteCosts:false,section:'structure'},f=await mountedWbs(props,projectControls(true,true,false));let tree=f.render();expect(f.send).not.toHaveBeenCalled();
 const change=(label:string,value:string)=>{const control=wbsNodes(wbsField(tree,label)).find(node=>node.type===wbsFoundation.Select||node.type===wbsFoundation.TextArea)!;expect(control.props.appearance).toBe('standard');(control.props.onChange as (event:unknown)=>void)({target:{value}});tree=f.render();};change('Inspect a work package','nested-package');change('Task to assign','unassigned-task');change('Review reason','Reviewed native source versions');
 const form={id:'actual-wbs-task-form'} as unknown as HTMLFormElement,assign=wbsNodes(tree).find(node=>node.type===wbsFoundation.FormLayout&&wbsNodes(node).some(child=>child.type===wbsFoundation.Button&&child.props.children==='Assign task'))!;await (assign.props.onSubmit as (event:unknown)=>Promise<void>)({preventDefault(){},currentTarget:form});
 expect(f.send).toHaveBeenLastCalledWith('projects/project/structure',{expectedVersion:4,reason:'Reviewed native source versions',action:'assign-task',taskId:'unassigned-task',taskVersion:7,milestoneId:'nested-package',milestoneVersion:1,bindingVersion:0},undefined,[form]);tree=f.render();expect(wbsNodes(wbsField(tree,'Inspect a work package')).find(node=>node.type===wbsFoundation.Select)!.props.value).toBe('nested-package');change('Approved actual source','work_log:time');
 const actualForm={id:'actual-wbs-time-form'} as unknown as HTMLFormElement,link=wbsNodes(tree).find(node=>node.type===wbsFoundation.FormLayout&&wbsNodes(node).some(child=>child.type===wbsFoundation.Button&&child.props.children==='Assign actual to package'))!;await (link.props.onSubmit as (event:unknown)=>Promise<void>)({preventDefault(){},currentTarget:actualForm});expect(f.send).toHaveBeenLastCalledWith('projects/project/structure',{expectedVersion:4,reason:'Reviewed native source versions',action:'link-actual',milestoneId:'nested-package',milestoneVersion:1,sourceKind:'work_log',sourceId:'time',sourceVersion:9},undefined,[actualForm]);
});
test('the actual WBS handoff keeps its standard right-drawer owner fields and controlled discard without resetting the shared review reason',async()=>{
 const props:ComponentProps<typeof ProjectStructureConsole>={base:'/holdings/holding',graph:graphForUi(),handoffs:[],actorId:'owner',people:[{user_id:'member',legal_name:'Independent receiver'}],members:['member'],workLogs:[],costAllocations:[],canWriteCosts:false,section:'handoff'},f=await mountedWbs(props,projectControls(false,true,false));let tree=f.render(),disclosure=wbsNodes(tree).find(node=>node.type===WbsDisclosure)!;expect(disclosure.props.appearance).toBe('standard');expect(disclosure.props.drawerTitle).toBe('Send project for acceptance');expect(disclosure.props.dismissDisabled).toBe(false);
 for(const [label,value] of [['Receiving member','member'],['Handoff evidence','Retained completed work evidence'],['Review reason','Independent source review']]){const control=wbsNodes(wbsField(tree,label)).find(node=>node.type===wbsFoundation.Select||node.type===wbsFoundation.TextArea)!;(control.props.onChange as (event:unknown)=>void)({target:{value}});tree=f.render();}
 disclosure=wbsNodes(tree).find(node=>node.type===WbsDisclosure)!;(disclosure.props.onDiscard as ()=>void)();tree=f.render();expect(wbsNodes(wbsField(tree,'Receiving member')).find(node=>node.type===wbsFoundation.Select)!.props.value).toBe('');expect(wbsNodes(wbsField(tree,'Handoff evidence')).find(node=>node.type===wbsFoundation.TextArea)!.props.value).toBe('');expect(wbsNodes(wbsField(tree,'Review reason')).find(node=>node.type===wbsFoundation.TextArea)!.props.value).toBe('Independent source review');expect(f.send).not.toHaveBeenCalled();
});


// Closed WBS recovery is deliberately independent from the legacy generic
// Project command callers, whose remaining migration is recorded separately.
import {createProjectStructureCommands,type ProjectStructureCurrent} from '@erpx/projects-ui/lib/project-structure-command';
import {ProjectStructureRecovery as WbsRecovery} from '@erpx/projects-ui/components/project-structure-recovery';
import {hasUnsavedWork as wbsHasUnsavedWork} from '@erpx/work-projection-ui/lib/context-switch';
function wbsCurrent():ProjectStructureCurrent{return {base:'/holdings/holding',graph:graphForUi(),handoffs:[],actorId:'owner',canWriteCosts:false,people:[{user_id:'member',legal_name:'Receiver'}],members:['member'],workLogs:[],costAllocations:[],purchases:projectControls(true,true,false),draftVersion:1};}
const wbsTaskInput={action:'assign-task',expectedVersion:4,taskId:'task',taskVersion:1,milestoneId:'milestone',milestoneVersion:1,bindingVersion:1,reason:'Reviewed exact task and package versions'};
function wbsNative(input:Record<string,unknown>,key:string){return {id:'project',version:Number(input.expectedVersion)+1,status:input.action==='prepare-handoff'?'handoff_pending':input.action==='accept-handoff'?'completed':'active',...(input.action==='assign-task'||input.action==='unassign-task'?{taskId:input.taskId,bindingVersion:input.action==='assign-task'?Number(input.bindingVersion)+1:0}:{}),...(input.action==='link-actual'?{actualId:`project-package-actual-${key}`}:{}) ,...(input.action==='prepare-handoff'?{handoffId:`project-handoff-${key}`,snapshotSha256:'a'.repeat(64)}:{})};}
function wbsReply(input:Record<string,unknown>,key:string){return Response.json({data:wbsNative(input,key)});}
test.each(['revision','removed','Company','source'] as const)('closed WBS withholds an ORIGINAL-JSON late %s and replays the exact original form/body/key under fresh native history',async kind=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let current=wbsCurrent(),edit='original',started!:()=>void,release!:()=>void;const began=new Promise<void>(resolve=>{started=resolve;}),hold=new Promise<void>(resolve=>{release=resolve;}),form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement,requests:{body:BodyInit|null|undefined;key:string;completion:unknown}[]=[];class OriginalJson extends Response{override async json(){started();await hold;return super.json();}}
 const commands=createProjectStructureCommands(async(_url,init,completion)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!,input=JSON.parse(String(init?.body));requests.push({key,body:init?.body,completion});return requests.length===1?new OriginalJson(JSON.stringify({data:wbsNative(input,key)})):wbsReply(input,key);},()=> 'wbs-original-key');commands.bind(()=>current);const pending=commands.send(wbsTaskInput,[{form,formEditVersion:'original'}]);await began;edit='newer';if(kind==='revision')browser.node.dataset.workRevision='2';else if(kind==='removed')browser.remove();else if(kind==='Company')browser.node.dataset.workCompany='foreign';else current={...current,graph:{...current.graph,project:{...current.graph.project,version:5}}};release();await expect(pending).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(commands.hasPending()).toBe(true);expect(browser.events).toEqual([]);
 browser.node.dataset.workRevision='1';browser.node.dataset.workCompany='company';browser.restore();current={...wbsCurrent(),graph:{...graphForUi(),project:{...project,version:5}},purchases:projectControls(false,true,false),draftVersion:2};const result=await commands.retry();expect(result.unchanged()).toBe(false);expect(requests[1]).toEqual(requests[0]);expect(result.acknowledge()).toBe(true);expect(result.acknowledge()).toBe(false);expect(commands.hasPending()).toBe(false);expect(browser.events).toEqual([]);
});
test.each([403,409])('closed WBS retains even its FIRST typed %s and never substitutes a new body or native target',async status=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let current=wbsCurrent();const calls:{url:string;body:BodyInit|null|undefined;key:string}[]=[],commands=createProjectStructureCommands(async(url,init)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!;calls.push({url:String(url),body:init?.body,key});return calls.length===1?Response.json({error:{message:'Current receipt authority unavailable'}},{status}):wbsReply(JSON.parse(String(init?.body)),key);},()=> 'wbs-receipt');commands.bind(()=>current);await expect(commands.send(wbsTaskInput)).rejects.toThrow('authority');expect(commands.hasPending()).toBe(true);await expect(commands.send({...wbsTaskInput,reason:'A newer unsent reason'})).rejects.toThrow('Recover the original');expect(calls).toHaveLength(1);
 current={...current,graph:{...current.graph,isProjectOwner:false}};await expect(commands.retry()).rejects.toThrow('current Project role');expect(calls).toHaveLength(1);expect(commands.hasPending()).toBe(true);current={...wbsCurrent(),purchases:projectControls(false,true,false)};const result=await commands.retry();expect(calls[1]).toEqual(calls[0]);expect(result.acknowledge()).toBe(true);expect(calls.every(call=>call.url==='/api/v1/holdings/holding/projects/project/structure')).toBe(true);
});
test('closed WBS rejects a different native Project receipt and a later owner-source change without losing the original attempt',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let current=wbsCurrent(),call=0;const commands=createProjectStructureCommands(async(_url,init)=>{const input=JSON.parse(String(init?.body)),key=new Headers(init?.headers).get('Idempotency-Key')!;return ++call===1?Response.json({data:{...wbsNative(input,key),id:'foreign-project'}}):wbsReply(input,key);});commands.bind(()=>current);await expect(commands.send(wbsTaskInput)).rejects.toThrow('acknowledgement');expect(commands.hasPending()).toBe(true);const result=await commands.retry();current={...current,graph:{...current.graph,project:{...project,version:5}}};expect(()=>result.acknowledge()).toThrow('Project source');expect(commands.hasPending()).toBe(true);expect((await commands.retry()).acknowledge()).toBe(true);
});
async function mountedWbsRecovery(initial:ComponentProps<typeof ProjectStructureConsole>){
 const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),paths=['modules/projects/ui/src/components/use-project-structure-command.ts','modules/projects/ui/src/components/project-structure-console.tsx'],values:unknown[]=[],effects=new Map<number,{dependencies?:unknown[];cleanup?:()=>void}>();let cursor=0,props=initial,purchases=projectControls(true,true,false);
 const useState=(initial:unknown)=>{const at=cursor++;if(!(at in values))values[at]=typeof initial==='function'?initial():initial;return [values[at],(value:unknown)=>{values[at]=typeof value==='function'?value(values[at]):value;}];},useRef=(initial:unknown)=>{const [ref]=useState(()=>({current:initial}));return ref;},effect=(run:()=>void|(()=>void),dependencies?:unknown[])=>{const at=cursor++,old=effects.get(at);if(!old||!dependencies||dependencies.some((value,index)=>value!==old.dependencies?.[index])){old?.cleanup?.();effects.set(at,{dependencies,cleanup:run()||undefined});}},router={refresh:vi.fn()};
 const {announceWorkChange}=await import('@erpx/work-projection-ui/lib/work-refresh'),{registerUnsavedWork,contextIsSwitching}=await import('@erpx/work-projection-ui/lib/context-switch'),parts:string[]=[];
 for(const path of paths){const source=await readFile(new URL('../../../'+path,import.meta.url),'utf8'),file=ts.createSourceFile(path,source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);parts.push(...file.statements.filter(node=>ts.isFunctionDeclaration(node)).map(node=>node.getText(file)));}
 const code=ts.transpileModule(parts.join('\n'),{compilerOptions:{esModuleInterop: false, module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022,jsx:ts.JsxEmit.React,jsxFactory:'createElement'}}).outputText,ports={createElement,useState,useRef,useEffect:effect,useLayoutEffect:effect,useTransition:()=>[false,(run:()=>void)=>run()],useRouter:()=>router,createProjectStructureCommands,announceWorkChange,registerUnsavedWork,contextIsSwitching,...wbsFoundation,Link:WbsRecordLink,TimeText:WbsTimeText,minorToDecimal:wbsMinorToDecimal,canonicalUiHref:wbsCanonical,FormDisclosure:WbsDisclosure,ProjectStructureRecovery:WbsRecovery,styles:new Proxy({}, {get:(_target,name)=>String(name)}),projectPurchased:wbsPurchased,projectStructurePurchased:wbsStructurePurchased,useProjectPurchases:()=>purchases},owner=new Function(...Object.keys(ports),`const exports={};${code}\nreturn ProjectStructureConsole;`)(...Object.values(ports)) as (props:ComponentProps<typeof ProjectStructureConsole>)=>ReactElement<Record<string,unknown>>;
 return {router,render:()=>{cursor=0;return owner(props);},props:(next:ComponentProps<typeof ProjectStructureConsole>,nextPurchases=purchases)=>{props=next;purchases=nextPurchases;},close:()=>effects.forEach(effect=>effect.cleanup?.())};
}
test('actual closed WBS drawer retains a newer form across unknown close/reopen, revoked role and original native replay without reset or navigation',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';const props:ComponentProps<typeof ProjectStructureConsole>={base:'/holdings/holding',graph:graphForUi(),handoffs:[],actorId:'owner',people:[{user_id:'member',legal_name:'Receiver'}],members:['member'],workLogs:[],costAllocations:[],canWriteCosts:false,section:'handoff'},component=await mountedWbsRecovery(props),calls:{body:BodyInit|null|undefined;key:string}[]=[];let formEdit='original';const form={isConnected:true,getAttribute:()=>formEdit} as unknown as HTMLFormElement;
 vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!;calls.push({body:init?.body,key});if(calls.length===1)throw Error('Original handoff result lost');return wbsReply(JSON.parse(String(init?.body)),key);});
 try{
  let tree=component.render();const change=(label:string,value:string)=>{const control=wbsNodes(wbsField(tree,label)).find(node=>node.type===wbsFoundation.Select||node.type===wbsFoundation.TextArea)!;(control.props.onChange as (event:unknown)=>void)({target:{value}});(tree.props.onChangeCapture as ()=>void)();tree=component.render();};change('Receiving member','member');change('Handoff evidence','Original reviewed handoff evidence');let drawer=wbsNodes(tree).find(node=>node.type===WbsDisclosure)!;(drawer.props.onToggle as (event:unknown)=>void)({currentTarget:{open:true}});tree=component.render();const nativeForm=wbsNodes(tree).find(node=>node.type===wbsFoundation.FormLayout&&wbsNodes(node).some(child=>child.type===wbsFoundation.Button&&child.props.children==='Send for acceptance'))!;await (nativeForm.props.onSubmit as (event:unknown)=>Promise<void>)({preventDefault(){},currentTarget:form});tree=component.render();expect(wbsHasUnsavedWork()).toBe(true);expect(wbsNodes(tree).filter(node=>node.type===WbsRecovery&&node.props.pending)).toHaveLength(2);
  formEdit='newer';change('Handoff evidence','Newer retained handoff evidence');drawer=wbsNodes(tree).find(node=>node.type===WbsDisclosure)!;expect(drawer.props.dismissDisabled).toBe(true);(drawer.props.onDiscard as ()=>void)();tree=component.render();expect(wbsNodes(wbsField(tree,'Handoff evidence')).find(node=>node.type===wbsFoundation.TextArea)!.props.value).toBe('Newer retained handoff evidence');(wbsNodes(tree).find(node=>node.props.children==='Close and retain request')!.props.onClick as ()=>void)();tree=component.render();expect(wbsNodes(tree).find(node=>node.type===WbsDisclosure)!.props.open).toBe(false);
  component.props({...props,graph:{...props.graph,isProjectOwner:false}},projectControls(false,false,false));tree=component.render();expect(wbsNodes(tree).some(node=>node.type===WbsRecovery&&node.props.pending)).toBe(true);expect(wbsNodes(tree).find(node=>node.type===WbsDisclosure)).toBeDefined();await (wbsNodes(tree).find(node=>node.type===WbsRecovery)!.props.retry as ()=>Promise<unknown>)();tree=component.render();expect(calls).toHaveLength(1);expect(wbsHasUnsavedWork()).toBe(true);(wbsNodes(tree).find(node=>node.props.children==='Reopen retained handoff form')!.props.onClick as ()=>void)();tree=component.render();expect(wbsNodes(tree).find(node=>node.type===WbsDisclosure)!.props.open).toBe(true);
  component.props({...props,graph:{...props.graph,project:{...project,version:5,lifecycle_status:'handoff_pending'}}},projectControls(false,true,false));tree=component.render();await (wbsNodes(tree).find(node=>node.type===WbsRecovery)!.props.retry as ()=>Promise<unknown>)();tree=component.render();expect(calls[1]).toEqual(calls[0]);expect(wbsNodes(wbsField(tree,'Handoff evidence')).find(node=>node.type===wbsFoundation.TextArea)!.props.value).toBe('Newer retained handoff evidence');expect(component.router.refresh).toHaveBeenCalledTimes(1);expect(browser.events.filter(event=>event.type==='erpx:record-command-saved')).toEqual([]);expect(wbsHasUnsavedWork()).toBe(false);
 }finally{component.close();}
});
test('actual closed WBS hook does not reset, acknowledge or refresh after Work changes during ORIGINAL handoff JSON',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let started!:()=>void,release!:()=>void;const decoding=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;}),props:ComponentProps<typeof ProjectStructureConsole>={base:'/holdings/holding',graph:graphForUi(),handoffs:[],actorId:'owner',people:[{user_id:'member',legal_name:'Receiver'}],members:['member'],workLogs:[],costAllocations:[],canWriteCosts:false,section:'handoff'},component=await mountedWbsRecovery(props),calls:{body:BodyInit|null|undefined;key:string}[]=[];
 class OriginalBody extends Response{override async json(){started();await pause;return super.json();}}
 vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!,input=JSON.parse(String(init?.body));calls.push({key,body:init?.body});return calls.length===1?new OriginalBody(JSON.stringify({data:wbsNative(input,key)})):wbsReply(input,key);});
 try{
  let tree=component.render();for(const [label,value] of [['Receiving member','member'],['Handoff evidence','Captured original handoff evidence']]){const field=wbsNodes(wbsField(tree,label)).find(node=>node.type===wbsFoundation.Select||node.type===wbsFoundation.TextArea)!;(field.props.onChange as (event:unknown)=>void)({target:{value}});(tree.props.onChangeCapture as ()=>void)();tree=component.render();}const form={isConnected:true,getAttribute:()=> 'original'} as unknown as HTMLFormElement,nativeForm=wbsNodes(tree).find(node=>node.type===wbsFoundation.FormLayout&&wbsNodes(node).some(child=>child.type===wbsFoundation.Button&&child.props.children==='Send for acceptance'))!;
  const request=(nativeForm.props.onSubmit as (event:unknown)=>Promise<void>)({preventDefault(){},currentTarget:form});await decoding;browser.node.dataset.workRevision='changed';release();await request;tree=component.render();expect(component.router.refresh).not.toHaveBeenCalled();expect(browser.events).toEqual([]);expect(wbsHasUnsavedWork()).toBe(true);expect(wbsNodes(wbsField(tree,'Handoff evidence')).find(node=>node.type===wbsFoundation.TextArea)!.props.value).toBe('Captured original handoff evidence');expect(wbsNodes(tree).some(node=>node.type===WbsRecovery&&node.props.pending)).toBe(true);
  browser.node.dataset.workRevision='1';await (wbsNodes(tree).find(node=>node.type===WbsRecovery)!.props.retry as ()=>Promise<unknown>)();tree=component.render();expect(calls[1]).toEqual(calls[0]);expect(component.router.refresh).toHaveBeenCalledTimes(1);expect(wbsNodes(wbsField(tree,'Handoff evidence')).find(node=>node.type===wbsFoundation.TextArea)!.props.value).toBe('');expect(browser.events.filter(event=>event.type==='erpx:record-command-saved')).toHaveLength(1);expect(wbsHasUnsavedWork()).toBe(false);
 }finally{component.close();}
});
test.each(['task','actual','handoff'] as const)('closed WBS validates request-specific native %s identity before releasing its key',async kind=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';const current=wbsCurrent(),input=kind==='task'?wbsTaskInput:kind==='actual'?{action:'link-actual',expectedVersion:4,milestoneId:'milestone',milestoneVersion:1,sourceKind:'work_log',sourceId:'time',sourceVersion:1,reason:'Reviewed native approved time'}:{action:'prepare-handoff',expectedVersion:4,recipientId:'member',evidence:'Original completed work evidence',reason:'Independent handoff review'};let calls=0;const requests:{body:BodyInit|null|undefined;key:string}[]=[],commands=createProjectStructureCommands(async(_url,init)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!,raw=JSON.parse(String(init?.body)),native=wbsNative(raw,key);requests.push({body:init?.body,key});return ++calls===1?Response.json({data:{...native,...(kind==='task'?{taskId:'foreign-task'}:kind==='actual'?{actualId:'foreign-actual'}:{handoffId:'foreign-handoff'})}}):Response.json({data:native});},()=> 'closed-native');commands.bind(()=>current);await expect(commands.send(input)).rejects.toThrow('acknowledgement');expect(commands.hasPending()).toBe(true);expect((await commands.retry()).acknowledge()).toBe(true);expect(requests[1]).toEqual(requests[0]);
});
test.each([false,true])('closed WBS releases only its first proven incomplete handoff rollback (earlier unknown %s)',async unknown=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let current=wbsCurrent(),key=0;const calls:{body:BodyInit|null|undefined;key:string}[]=[],input={action:'prepare-handoff',expectedVersion:4,recipientId:'member',evidence:'Original reviewed delivery evidence',reason:'Independent reviewed handoff'},commands=createProjectStructureCommands(async(_url,init)=>{const id=new Headers(init?.headers).get('Idempotency-Key')!;calls.push({body:init?.body,key:id});if(unknown&&calls.length===1)throw Error('The original native result was lost');return calls.length===(unknown?2:1)?Response.json({error:{code:'PROJECT_HANDOFF_INCOMPLETE',message:'Complete original work and reviews first'}},{status:409}):wbsReply(JSON.parse(String(init?.body)),id);},()=>`handoff-rollback-${++key}`);commands.bind(()=>current);
 if(unknown)await expect(commands.send(input)).rejects.toThrow('lost');await expect(unknown?commands.retry():commands.send(input)).rejects.toThrow('Complete original work');expect(commands.hasPending()).toBe(unknown);expect(browser.events).toEqual([]);
 if(unknown){await expect(commands.send({...input,evidence:'Newer unsent evidence'})).rejects.toThrow('Recover the original');expect(new Set(calls.map(call=>call.key)).size).toBe(1);const original=await commands.retry();expect(original.acknowledge()).toBe(true);expect(calls[2]).toEqual(calls[0]);}
 else{current={...current,graph:{...current.graph,project:{...project,version:5}}};const next=await commands.send({...input,expectedVersion:5,evidence:'Work completed under the current Project version'});expect(next.acknowledge()).toBe(true);expect(calls.map(call=>call.key)).toEqual(['handoff-rollback-1','handoff-rollback-2']);expect(browser.events).toEqual([]);}
});

// Closed Milestones and Actuals recovery. The original generic Project helper
// remains covered above for its still-unmigrated editors.
import {Fragment as recordFragment} from 'react';
import {createProjectRecordCommands,type ProjectRecordCurrent,type ProjectRecordOwner} from '@erpx/projects-ui/lib/project-record-command';
import {ProjectRecordRecovery as RecordRecovery} from '@erpx/projects-ui/components/project-record-recovery';
import type {ProjectCostAllocationRow,ProjectCostSourceRow} from '@erpx/projects-server/public/rules/record-command-inputs';
import {ProjectActualsConsole as LoadedProjectActualsConsole} from '@erpx/records-ui/components/loaders/modules--project-actuals';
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
async function mountedProjectRecords<Props extends ComponentProps<typeof ProjectMilestoneConsole>|ComponentProps<typeof ProjectActualsConsole>>(name:'ProjectMilestoneConsole'|'ProjectActualsConsole',initial:Props){
 const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),paths=['modules/projects/ui/src/components/use-project-record-command.ts',name==='ProjectMilestoneConsole'?'modules/projects/ui/src/components/project-milestones.tsx':'modules/projects/ui/src/components/project-actuals.tsx'],values:unknown[]=[],effects=new Map<number,{dependencies?:unknown[];cleanup?:()=>void}>();let cursor=0,props=initial,purchases=projectControls();
 const useState=(initial:unknown)=>{const at=cursor++;if(!(at in values))values[at]=typeof initial==='function'?initial():initial;return [values[at],(value:unknown)=>{values[at]=typeof value==='function'?value(values[at]):value;}];},useRef=(initial:unknown)=>{const [ref]=useState(()=>({current:initial}));return ref;},effect=(run:()=>void|(()=>void),dependencies?:unknown[])=>{const at=cursor++,old=effects.get(at);if(!old||!dependencies||dependencies.some((value,index)=>value!==old.dependencies?.[index])){old?.cleanup?.();effects.set(at,{dependencies,cleanup:run()||undefined});}},router={refresh:vi.fn()};
 const {announceWorkChange}=await import('@erpx/work-projection-ui/lib/work-refresh'),{registerUnsavedWork,contextIsSwitching}=await import('@erpx/work-projection-ui/lib/context-switch'),{localDateTimeCandidates,localMinuteAt}=await import('@erpx/work-projection-ui/lib/calendar-timeline'),{utcOffset}=await import('@erpx/platform-shared-ui/lib/ui-format'),parts:string[]=[];
 for(const path of paths){const source=await readFile(new URL('../../../'+path,import.meta.url),'utf8'),file=ts.createSourceFile(path,source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);parts.push(...file.statements.filter(node=>ts.isFunctionDeclaration(node)).map(node=>node.getText(file)));}
 const code=ts.transpileModule(parts.join('\n'),{compilerOptions:{esModuleInterop: false, module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022,jsx:ts.JsxEmit.React,jsxFactory:'createElement',jsxFragmentFactory:'recordFragment'}}).outputText,ports={createElement,recordFragment,useState,useRef,useEffect:effect,useLayoutEffect:effect,useTransition:()=>[false,(run:()=>void)=>run()],useRouter:()=>router,createProjectRecordCommands,announceWorkChange,registerUnsavedWork,contextIsSwitching,...wbsFoundation,FormDisclosure:WbsDisclosure,ProjectRecordRecovery:RecordRecovery,projectPurchased:wbsPurchased,useProjectPurchases:()=>purchases,useDisplayTimeZone:()=>({timeZone:'UTC'}),localDateTimeCandidates,localMinuteAt,utcOffset,TimeText:WbsTimeText},owner=new Function(...Object.keys(ports),`const exports={};${code}\nreturn ${name};`)(...Object.values(ports)) as (props:Props)=>ReactElement<Record<string,unknown>>;
 return {router,render:()=>{cursor=0;return owner(props);},props:(next:Props,nextPurchases=purchases)=>{props=next;purchases=nextPurchases;},close:()=>effects.forEach(effect=>effect.cleanup?.())};
}
function recordForm(tree:ReactNode,label:string){const form=wbsNodes(tree).find(node=>(node.type==='form'||node.type===wbsFoundation.FormLayout)&&wbsNodes(node).some(child=>child.type===wbsFoundation.Button&&child.props.children===label));if(!form)throw Error('The actual Project form is missing: '+label);return form;}
function recordField(tree:ReactNode,label:string){const normalized=(value:string)=>value.replace(/\s+/g,' ').trim(),field=wbsNodes(tree).find(node=>node.type===wbsFoundation.Field&&Array.isArray(node.props.children)&&normalized(node.props.children.filter(child=>typeof child==='string'||typeof child==='number').join(' '))===normalized(label));if(!field)throw Error('The actual Project field is missing: '+label);return field;}
function recordChange(tree:ReactNode,label:string,value:string,formLabel:string){const field=wbsNodes(recordField(tree,label)).find(node=>node.type===wbsFoundation.TextInput||node.type===wbsFoundation.Select)!;(field.props.onChange as (event:unknown)=>void)({target:{value}});(recordForm(tree,formLabel).props.onChangeCapture as ()=>void)();}
test('actual milestone pending drawer keeps newer fields, closes/reopens under revoked role, then rebases exact created identity before the next save',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';const props:ComponentProps<typeof ProjectMilestoneConsole>={base:'/holdings/holding',projectId:'project',projectOwnerId:'owner',members:['member'],people:[{user_id:'owner',legal_name:'Owner'}],milestones:[],canManage:true,ownerContext:recordOwner},component=await mountedProjectRecords('ProjectMilestoneConsole',props),calls:{url:string;body:string;key:string}[]=[];let edit='original';const form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement;
 vi.stubGlobal('fetch',async(url:RequestInfo|URL,init?:RequestInit)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!,body=String(init?.body);calls.push({url:String(url),body,key});if(calls.length===1)throw Error('Original create result lost');return Response.json({data:calls.length<3?recordReply('milestones',key):{id:`milestone-${calls[0].key}`,version:2}});});
 try{
  let tree=component.render();recordChange(tree,'Milestone title','Original title','Add milestone');tree=component.render();recordChange(tree,'Due date and time · UTC','2026-10-06T12:00','Add milestone');tree=component.render();(wbsNodes(tree).find(node=>node.type===WbsDisclosure)!.props.onToggle as (event:unknown)=>void)({currentTarget:{open:true}});tree=component.render();await (recordForm(tree,'Add milestone').props.onSubmit as (event:unknown)=>Promise<void>)({preventDefault(){},currentTarget:form});tree=component.render();expect(wbsHasUnsavedWork()).toBe(true);expect(wbsNodes(tree).filter(node=>node.type===RecordRecovery&&node.props.pending)).toHaveLength(2);
  edit='newer';recordChange(tree,'Milestone title','Newer retained title','Add milestone');tree=component.render();const drawer=wbsNodes(tree).find(node=>node.type===WbsDisclosure)!;expect(drawer.props.dismissDisabled).toBe(true);(drawer.props.onDiscard as ()=>void)();(wbsNodes(tree).find(node=>node.props.children==='Close and retain milestone form')!.props.onClick as ()=>void)();tree=component.render();expect(wbsNodes(tree).find(node=>node.type===WbsDisclosure)!.props.open).toBe(false);
  component.props({...props,canManage:false,ownerContext:{...recordOwner,isProjectOwner:false}},projectControls(false,false));tree=component.render();await (wbsNodes(tree).find(node=>node.type===RecordRecovery)!.props.retry as ()=>Promise<unknown>)();expect(calls).toHaveLength(1);(wbsNodes(tree).find(node=>node.props.children==='Reopen retained milestone form')!.props.onClick as ()=>void)();tree=component.render();expect(wbsNodes(wbsField(tree,'Milestone title')).find(node=>node.type===wbsFoundation.TextInput)!.props.value).toBe('Newer retained title');
  const created={...milestone,id:`milestone-${calls[0].key}`,owner_user_id:'owner'};component.props({...props,milestones:[created],ownerContext:{...recordOwner,version:5}},projectControls());tree=component.render();await (wbsNodes(tree).find(node=>node.type===RecordRecovery)!.props.retry as ()=>Promise<unknown>)();tree=component.render();expect(calls[1]).toEqual(calls[0]);expect(component.router.refresh).toHaveBeenCalledTimes(1);expect(wbsNodes(wbsField(tree,'Milestone title')).find(node=>node.type===wbsFoundation.TextInput)!.props.value).toBe('Newer retained title');expect(browser.events.filter(event=>event.type==='erpx:record-command-saved')).toEqual([]);
  await (recordForm(tree,'Add milestone').props.onSubmit as (event:unknown)=>Promise<void>)({preventDefault(){},currentTarget:form});tree=component.render();expect(calls[2].url).toBe(`/api/v1/holdings/holding/projects/project/milestones/${created.id}`);expect(JSON.parse(calls[2].body)).toMatchObject({title:'Newer retained title',expectedVersion:1});expect(calls[2].key).not.toBe(calls[0].key);expect(wbsNodes(wbsField(tree,'Milestone title')).find(node=>node.type===wbsFoundation.TextInput)!.props.value).toBe('');expect(wbsHasUnsavedWork()).toBe(false);
 }finally{component.close();}
});
test('actual Actuals stores remain independent; ORIGINAL time JSON drift cannot clear a newer draft or hide cost recovery after permission loss',async()=>{
 const browser=workerBrowser();browser.node.dataset.workUser='owner';let started!:()=>void,release!:()=>void;const decoding=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;}),props:ComponentProps<typeof ProjectActualsConsole>={base:'/holdings/holding',projectId:'project',isProjectOwner:true,workLogs:[],costs:[],costSources:[recordCostSource],canReadCosts:true,canWriteCosts:true,canApproveCosts:true,ownerContext:recordOwner},component=await mountedProjectRecords('ProjectActualsConsole',props),calls:{url:string;body:string;key:string}[]=[];let edit='original';const form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement;
 class OriginalJson extends Response{override async json(){started();await pause;return super.json();}}
 vi.stubGlobal('fetch',async(url:RequestInfo|URL,init?:RequestInit)=>{const key=new Headers(init?.headers).get('Idempotency-Key')!,path=String(url);calls.push({url:path,body:String(init?.body),key});if(path.includes('/finance/'))throw Error('Original Finance allocation result lost');return calls.filter(call=>call.url===path).length===1?new OriginalJson(JSON.stringify({data:recordReply('time',key)})):Response.json({data:recordReply('time',key)});});
 try{
  let tree=component.render();recordChange(tree,'Work date','2026-10-06','Submit project hours');tree=component.render();const pending=(recordForm(tree,'Submit project hours').props.onSubmit as (event:unknown)=>Promise<void>)({preventDefault(){},currentTarget:form});await decoding;browser.node.dataset.workRevision='changed';release();await pending;tree=component.render();expect(component.router.refresh).not.toHaveBeenCalled();expect(wbsHasUnsavedWork()).toBe(true);expect(browser.events).toEqual([]);
  browser.node.dataset.workRevision='1';edit='newer';recordChange(tree,'Work date','2026-10-07','Submit project hours');tree=component.render();recordChange(tree,'Posted expense source','actual-line','Submit cost allocation');tree=component.render();recordChange(tree,'Allocated amount','1.00','Submit cost allocation');tree=component.render();await (recordForm(tree,'Submit cost allocation').props.onSubmit as (event:unknown)=>Promise<void>)({preventDefault(){},currentTarget:form});tree=component.render();expect(calls[1].key).not.toBe(calls[0].key);expect(wbsNodes(tree).filter(node=>node.type===RecordRecovery&&node.props.pending)).toHaveLength(2);
  component.props({...props,editable:false,canReadCosts:false,canWriteCosts:false,ownerContext:{...recordOwner,version:5,lifecycleStatus:'completed',canWriteCosts:false}},projectControls(false,false));tree=component.render();expect(wbsNodes(tree).filter(node=>node.type===RecordRecovery&&node.props.pending)).toHaveLength(2);await (wbsNodes(tree).filter(node=>node.type===RecordRecovery&&node.props.pending)[1].props.retry as ()=>Promise<unknown>)();expect(calls).toHaveLength(2);
  component.props({...props,ownerContext:{...recordOwner,version:5}});tree=component.render();await (wbsNodes(tree).find(node=>node.type===RecordRecovery&&node.props.pending)!.props.retry as ()=>Promise<unknown>)();tree=component.render();expect(calls[2]).toEqual(calls[0]);expect(wbsNodes(wbsField(tree,'Work date')).find(node=>node.type===wbsFoundation.TextInput)!.props.value).toBe('2026-10-07');expect(component.router.refresh).toHaveBeenCalledTimes(1);expect(browser.events.filter(event=>event.type==='erpx:record-command-saved')).toEqual([]);expect(wbsNodes(tree).filter(node=>node.type===RecordRecovery&&node.props.pending)).toHaveLength(1);
 }finally{component.close();}
});
test('actual Project detail SSR binds minimal native owner identity to both record consoles without private IAM or a full People dependency',async()=>{
 projectDisplayFixture();for(const view of ['structure','actuals']){const page=await ProjectDetailPage({params:Promise.resolve({holdingSlug:'holding',id:'project'}),searchParams:Promise.resolve({view})}),type=view==='structure'?LoadedProjectMilestoneConsole:LoadedProjectActualsConsole,console=projectClient<{ownerContext:ProjectRecordOwner}>(page,type);expect(console).toBeDefined();expect(console!.props.ownerContext).toEqual({companyId:'company',actorId:'owner',projectId:'project',version:4,lifecycleStatus:'active',isProjectOwner:true,canWriteCosts:true,canApproveCosts:true});expect(JSON.stringify(console!.props.ownerContext)).not.toContain('assignments');}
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
