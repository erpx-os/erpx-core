import { beforeEach, expect, it, vi } from "vitest";
import { createElement, isValidElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
const ports = vi.hoisted(() => ({ presentation: vi.fn(), schedules: vi.fn(), editor: vi.fn() }));
vi.mock("@erpx/work-projection-server/public/presentation-context-queries", () => ({ staffPresentationQueries: ports.presentation }));
vi.mock("next/headers", () => ({ headers: async () => new Headers({host: "acme.jesadakorn.com"}) }));
vi.mock("@erpx/operations-ui/public/native-routines-read", async load => ({
  ...(await load<typeof import("@erpx/operations-ui/public/native-routines-read")>()),
  nativeRoutineTemplatesAvailable: () => true,
  nativeRoutineTemplateList: async () => [],
  nativeRoutineTemplateSchedules: ports.schedules,
  nativeRoutineEditorContext: ports.editor,
}));
vi.mock("@erpx/platform-workplace/components/flow-panel", () => ({ documentFlow: async () => ({ canAct: true }), FlowPanel: () => null }));
vi.mock("@erpx/platform-runtime-server/public/administration",()=>({administrationAccess:async()=>({sections:[],manageOrganization:false})}));
vi.mock("next/navigation", () => ({ notFound: () => { throw Error("NOT_FOUND"); }, forbidden: () => { throw Error("FORBIDDEN"); }, redirect: (href: string) => { throw Error("REDIRECT:" + href); }, unstable_rethrow: () => {}, useRouter: () => ({ refresh: vi.fn() }), usePathname: () => "/holdings/acme/work", useSearchParams: () => new URLSearchParams() }));
import {StaffPicker} from '@erpx/work-projection-ui/components/staff-work-controls';
import Routines from '@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/routine-templates/screen';
import Routine from '@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/routine-templates/[id]/screen';

const source = {
  people: [{ user_id: "worker", legal_name: "Worker", department_id: "engineering", level_id: "engineer", level_name: "Engineer",
    person_id: "private-person", engagement_id: "private-engagement", engagement_version: 73, manager_person_id: "private-manager", worker_type: "employee", self_service_top_level: true }],
  levels: [{ id: "engineer", name: "Engineer", rank: 4, version: 19, code: "private-level-code", active: 1 }],
  departments: [{ id: "engineering", display_name: "Engineering", person_id: "private-head", version: 61, head_name: "Private head" }],
  canManage: true,
};
const expected = { people: [{ user_id: "worker", legal_name: "Worker", department_id: "engineering", level_id: "engineer", level_name: "Engineer" }],
  levels: [{ id: "engineer", name: "Engineer", rank: 4 }], departments: [{ id: "engineering", display_name: "Engineering" }] };
function optionProps(tree: ReactNode): unknown[] {
  if (Array.isArray(tree)) return tree.flatMap(optionProps);
  if (!isValidElement<{ options?: unknown; children?: ReactNode }>(tree)) return [];
  return [...("options" in tree.props ? [tree.props.options] : []), ...optionProps(tree.props.children)];
}
function projectProps(tree:ReactNode):unknown[]{if(Array.isArray(tree))return tree.flatMap(projectProps);if(!isValidElement<{projects?:unknown;children?:ReactNode}>(tree))return [];return [...('projects'in tree.props?[tree.props.projects]:[]),...projectProps(tree.props.children)];}
function taskPresentation(){return { actor: { userId: "worker", companyId: "company", assignmentId: "assignment", beta: false }, base: "/holdings/acme", options: source, projects: [], staff: { user_id: "worker" },
    queries: { getWorkCapabilities: async () => ({ creation: [{ kind: "task" }] }), taskSocialOrigin: async () => null,
      taskDetail: async () => ({ task: { id: "task", title: "Task", state: "in_progress", description: "Instructions", due_at: null, project_id: null, creator_name: "Worker", assignee_name: "Worker", revision: 1, version: 2 }, permittedActions: ["revise", "cancel", "delegate"], approval: null }) } };}
beforeEach(() => {
  ports.presentation.mockClear();
  ports.editor.mockReset();
  ports.presentation.mockResolvedValue(taskPresentation());
});
it("preserves actual staff department and level picker labels using display fields only", async () => {
  const options = expected as unknown as Parameters<typeof StaffPicker>[0]["options"];
  const html = renderToStaticMarkup(createElement(StaffPicker, { appearance: "standard", label: "Assignee", value: "worker", onChange: () => {}, options }));
  for (const label of ["Department filter", "Level filter", "Engineering", "Engineer · rank 4", "Worker · Engineer"]) expect(html).toContain(label);
  for (const field of ["private-person", "private-engagement", "private-manager", "private-head", "private-level-code"]) expect(html).not.toContain(field);
});
const routineProjects=[{id:'project',title:'Original project option'}];
function mockRoutineEditor() {
  projectTaskPorts.actor.mockResolvedValueOnce({...projectTaskActor,beta:false,authority:{sessionId:'test-session',revision:7,assignmentVersion:3}});
  ports.editor.mockResolvedValueOnce({options:expected,projects:routineProjects,canWrite:true,purchases:null});
}
function expectNativeEditor() {
  expect(ports.presentation).not.toHaveBeenCalled();
  expect(ports.editor).toHaveBeenCalledExactlyOnceWith(expect.any(Request),'acme','worker');
  const [request]=ports.editor.mock.calls[0];
  expect(request.headers.get('x-erpx-context-revision')).toBe('7');
  expect(request.headers.get('x-erpx-context-assignment-version')).toBe('3');
}
it('opens actual standalone Routine collection with explicit optional Projects and display-only worker and Project choices',async()=>{
 mockRoutineEditor();
 const page=await Routines({params:Promise.resolve({holdingSlug:'acme'}),searchParams:Promise.resolve({})});expectNativeEditor();expect(optionProps(page)).toEqual([expected]);expect(projectProps(page)).toEqual([[{id:'project',title:'Original project option'}]]);expect(JSON.stringify([optionProps(page),projectProps(page)])).not.toContain('private-');
});
it('retains actual Routine detail edit and clone authority while projecting every optional picker to display fields',async()=>{
 ports.schedules.mockResolvedValueOnce({
   template:{id:'routine-source',title:'Original routine',description:'Reviewed source',creator_user_id:'worker',assignee_user_id:'worker',project_id:null,published:1,version:3,start_approvers_json:'[]',completion_approvers_json:'["reviewer"]'},
   canEdit:true,schedules:[],
 });
 mockRoutineEditor();
 const page=await Routine({params:Promise.resolve({holdingSlug:'acme',id:'routine-source'})});expectNativeEditor();expect(optionProps(page)).toEqual([expected,expected]);expect(projectProps(page)).toEqual([[{id:'project',title:'Original project option'}],[{id:'project',title:'Original project option'}]]);expect(JSON.stringify([optionProps(page),projectProps(page)])).not.toContain('private-');
 const [request, holding, template, user] = ports.schedules.mock.calls.at(-1)!;
 expect([holding, template, user]).toEqual(['acme', 'routine-source', 'worker']);
 expect(request.headers.get('x-erpx-context-revision')).toBe('7');
 expect(request.headers.get('x-erpx-context-assignment-version')).toBe('3');
});


const projectTaskPorts=vi.hoisted(()=>({resources:vi.fn(),actor:vi.fn(),project:vi.fn(),purchases:vi.fn(),staff:vi.fn(),settings:vi.fn(),calls:[] as string[]}));
vi.mock("@erpx/platform-runtime-server/public/runtime",()=>({holdingResources:projectTaskPorts.resources}));
vi.mock("@erpx/work-projection-server/public/page-error",()=>({pageError:(error:unknown)=>{throw error;}}));
vi.mock("@erpx/identity-access-server/public/authorization",()=>({requireWorkContext:projectTaskPorts.actor,publicScope:(actor:{scope:unknown})=>actor.scope}));
vi.mock("@erpx/projects-server/adapters/staff-projects",()=>({getProject:projectTaskPorts.project}));
vi.mock("@erpx/projects-server/adapters/purchases",()=>({projectPurchaseControls:projectTaskPorts.purchases}));
vi.mock("@erpx/operations-server/public/staff-policy",()=>({activeStaff:projectTaskPorts.staff}));
vi.mock("@erpx/operations-server/public/staff-settings",()=>({staffSettings:projectTaskPorts.settings}));
import {projectTaskCreationWorkspace} from '@erpx/projects-server/public/task-creation';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
const projectTaskActor:WorkContext={holdingId:'holding',holdingSlug:'acme',holdingName:'Actual Holding',companyId:'company',branchId:null,departmentId:null,userId:'worker',name:'Worker',email:'worker@example.test',assignmentId:'assignment',role:'holding_owner',assignmentScope:'holding',inherited:false,modules:['projects'],assignments:[],workspaces:[],scope:{kind:'holding',holdingId:'holding',holdingSlug:'acme',holdingName:'Actual Holding',companyId:'company'}};
function projectTaskSource(){
 projectTaskPorts.calls.length=0;for(const port of [projectTaskPorts.resources,projectTaskPorts.actor,projectTaskPorts.project,projectTaskPorts.purchases,projectTaskPorts.staff,projectTaskPorts.settings])port.mockReset();projectTaskPorts.actor.mockResolvedValue(projectTaskActor);projectTaskPorts.resources.mockResolvedValue({write:{native:'server-only-database'}});projectTaskPorts.project.mockImplementation(async()=>{projectTaskPorts.calls.push('project-owner');return {id:'project',title:'Actual reviewed Project',lifecycle_status:'active'};});projectTaskPorts.purchases.mockImplementation(async()=>{projectTaskPorts.calls.push('purchase-owner');return {'projects.wbs':{newWork:true,settleExisting:true,history:true,revision:'minimal-owner-revision'},'projects.tasks':{newWork:true,settleExisting:true,history:true,revision:'minimal-owner-revision'}};});projectTaskPorts.staff.mockImplementation(async()=>{projectTaskPorts.calls.push('current-worker');return source.people[0];});projectTaskPorts.settings.mockImplementation(async()=>{projectTaskPorts.calls.push('worker-display-source');return source;});
}
it('keeps native HR source rows out of actual Project-only Task creation Client props through the original workspace reader',async()=>{
 projectTaskSource();const before=structuredClone(source),workspace=await projectTaskCreationWorkspace(projectTaskActor,'project');
 expect(projectTaskPorts.calls).toEqual(['project-owner','purchase-owner','current-worker','worker-display-source']);expect(projectTaskPorts.project).toHaveBeenLastCalledWith({native:'server-only-database'},projectTaskActor,'project');expect(workspace.options).toEqual(expected);
 expect(workspace.project).toEqual({id:'project',title:'Actual reviewed Project',status:'active'});expect(JSON.stringify(workspace.options)).not.toContain('private-');expect(source).toEqual(before);expect(projectTaskActor.modules).toEqual(['projects']);
});

it('keeps the original Project owner denial ahead of every worker display source',async()=>{
 projectTaskSource();const denied=Error('Original Project authority denied');projectTaskPorts.project.mockRejectedValueOnce(denied);await expect(projectTaskCreationWorkspace(projectTaskActor,'project')).rejects.toBe(denied);expect(projectTaskPorts.purchases).not.toHaveBeenCalled();expect(projectTaskPorts.staff).not.toHaveBeenCalled();expect(projectTaskPorts.settings).not.toHaveBeenCalled();
});
it('keeps Project draining creation unavailable without querying private picker sources',async()=>{
 projectTaskSource();projectTaskPorts.purchases.mockResolvedValueOnce({'projects.wbs':{newWork:false,settleExisting:true,history:true,revision:'retained-owner-revision'},'projects.tasks':{newWork:false,settleExisting:true,history:true,revision:'retained-owner-revision'}});const workspace=await projectTaskCreationWorkspace(projectTaskActor,'project');expect(workspace.canCreate).toBe(false);expect(workspace.options).toEqual({people:[],levels:[],departments:[]});expect(projectTaskPorts.settings).not.toHaveBeenCalled();expect(projectTaskPorts.staff).toHaveBeenCalledExactlyOnceWith({native:'server-only-database'},'company','worker');
});


