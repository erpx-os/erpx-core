import {expect,it,vi} from "vitest";
import {createFrontAppService} from "@erpx/work-projection-server/application/front-app";
import {createFrontQuickAccessService} from "@erpx/work-projection-server/application/front-quick-access";
import {createListPageReader} from "@erpx/work-projection-server/application/list-page";
import {createStaffApiService,type StaffApiPorts} from "@erpx/work-projection-server/application/staff-api";
import {createStaffPageService} from "@erpx/work-projection-server/application/staff-page";
import {createNavigationContextService} from "@erpx/work-projection-server/application/navigation-context";
import {createNavigationCountService} from "@erpx/work-projection-server/application/navigation-counts";
import {createStorefrontIconService} from "@erpx/work-projection-server/application/front-icon";
import {createPageLayoutService,type PageLayoutUnit} from "@erpx/work-projection-server/application/page-layouts";
import {createFlowSettingsHubQuery} from "@erpx/work-projection-server/application/flow-settings-hub";
import {createRequestAdministrationQuery} from "@erpx/records-server/application/request-administration";
import type {WorkContext,AccountAccessContext} from "@erpx/identity-access-server/public/authorization";
import type {ActiveWorkSelection} from "@erpx/work-projection-server/domain/work-role-store";
import type {WorkspaceHoldingChoice} from "@erpx/work-projection-ui/lib/workspace-choice";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {nativeSocialPageDataSSR} from "@erpx/collaboration-server/public/native-social-page";
import * as nativeHttp from "@erpx/platform-runtime-server/public/native-http";
type FrontPorts = Parameters<typeof createFrontAppService>[0];
type FlowSettingsHubPorts = Parameters<typeof createFlowSettingsHubQuery>[0];
function only<T>(values:Partial<T>):T {return new Proxy(values,{get(target,name){if(name==="then")return undefined;if(name in target)return Reflect.get(target,name);throw Error(`Unexpected port ${String(name)}`);}}) as T;}
const actor={userId:"user",sessionId:"session",companyId:"company",holdingId:"holding",holdingSlug:"acme",role:"owner",assignmentId:"assignment",scope:{kind:"holding",holdingSlug:"acme"}} as unknown as WorkContext;
const error=(status:number,code:string,message:string)=>new ApiError(status,code,message);
const assignment={id:"assignment",role:"owner",companyId:"company",branchId:null,modules:[],scopeKind:"holding",scopeNodeId:"company",version:2} as AccountAccessContext["assignments"][number];
const access={sessionId:"session",expiresAt:2000,userId:"user",name:"User",email:"user@test.invalid",scope:{kind:"holding",holdingId:"holding",holdingSlug:"acme",companyId:"company"},assignments:[assignment],requestHeaders:new Headers()} as AccountAccessContext;
const selection:ActiveWorkSelection={session_id:"session",user_id:"user",company_id:"company",assignment_id:"assignment",assignment_version:2,revision:1,expires_at:1500};
function front(overrides:Partial<FrontPorts>={}){return createFrontAppService(only<FrontPorts>({error,isApiError:(value):value is ApiError=>value instanceof ApiError,now:()=>1000,prepareSlug:async()=>({id:"holding",slug:"acme"}),prepareHolding:async()=>{},restore:undefined,accountAccess:async()=>access,roles:async()=>new Map([["owner",{permissions:["pos.read"]}]]),selection:async()=>selection,...overrides}));}
it("reads Front roles for the requested Company even when another Company is the account default",async()=>{
 const service=front({accountAccess:async(_scope,options)=>({...access,scope:{...access.scope,companyId:options?.companyId??'another-default-company'}})});
 expect((await service.frontRoleState('acme','company','pos','holding')).selected?.id).toBe('assignment');
});
it("requires the selected role's current version and expiry for Front",async()=>{
 expect((await front().frontRoleState("acme","company","pos","holding")).selected?.id).toBe("assignment");
 for(const changed of [{...selection,expires_at:1000},{...selection,assignment_version:1}])expect((await front({selection:async()=>changed}).frontRoleState("acme","company","pos","holding")).selected).toBeUndefined();
});
it("rejects company mismatch and unsupported department assignments before selection",async()=>{
 await expect(front({accountAccess:async()=>({...access,scope:{...access.scope,companyId:"other"}})}).ensureFrontRole("acme","company","pos","holding")).rejects.toMatchObject({code:"FRONT_NOT_FOUND"});
 await expect(front({accountAccess:async()=>({...access,scope:{...access.scope,kind:"department",branchId:null,departmentId:"department",departmentSlug:"operations",departmentName:"Operations"}})}).ensureFrontRole("acme","company","pos","holding")).rejects.toMatchObject({code:"FRONT_ACCESS_DENIED"});
});
it("selects an eligible live assignment without changing remembered preferences",async()=>{
 let selected=false;const select=vi.fn(async()=>{selected=true;return selection;});
 const service=front({selection:async()=>selected?selection:null,select});await service.ensureFrontRole("acme","company","pos","holding");
 expect(select).toHaveBeenCalledWith(expect.objectContaining({assignmentVersion:2,revision:0,rememberPreference:false,expiresAt:2000}));
});
it("recovers a concurrent Front selection only after rereading current authority",async()=>{
 let selected=false;const service=front({selection:async()=>selected?selection:null,select:async()=>{selected=true;throw error(409,"WORK_CONTEXT_CHANGED","changed");}});
 expect((await service.ensureFrontRole("acme","company","pos","holding")).selected?.id).toBe("assignment");
 await expect(front({selection:async()=>null,select:async()=>{throw error(409,"WORK_CONTEXT_CHANGED","changed");}}).ensureFrontRole("acme","company","pos","holding")).rejects.toMatchObject({code:"WORK_CONTEXT_CHANGED"});
});
it('restores an eligible remembered Front role before falling back to the default without rewriting the preference',async()=>{
 let restored=false;const select=vi.fn<FrontPorts['select']>(),restore=vi.fn<NonNullable<FrontPorts['restore']>>(async()=>{restored=true;return selection;});
 const state=await front({selection:async()=>restored?selection:null,restore,select}).ensureFrontRole('acme','company','pos','holding');
 expect(state.selected?.id).toBe('assignment');expect(restore).toHaveBeenCalledExactlyOnceWith(access);expect(select).not.toHaveBeenCalled();
});
it("does not hide unexpected selection failures",async()=>{const failure=Error("connection refused");await expect(front({selection:async()=>null,select:async()=>{throw failure;}}).ensureFrontRole("acme","company","pos","holding")).rejects.toBe(failure);});
it("uses active owner lineage facts and rejects malformed Front locations",async()=>{
 const branchDepartment=vi.fn(async()=>({slug:"ops",branch_slug:"bkk"}));const service=front({facts:only<FrontPorts["facts"]>({branchDepartment})});
 expect(await service.frontScopeFromLocation("acme","company","branches/bkk/departments/ops")).toEqual({kind:"department",holdingSlug:"acme",branchSlug:"bkk",departmentSlug:"ops"});expect(branchDepartment).toHaveBeenCalledWith("company","ops","bkk");
 await expect(service.frontScopeFromLocation("acme","company","branches/bkk/extra")).rejects.toMatchObject({code:"WORKSPACE_NOT_FOUND"});
});
const company={id:"company",slug:"hotel",display_name:"Hotel",short_name:"  " ,accent_color:null,logo_attachment_id:"private-original",logo_publication_id:null};
it("does not fetch private original logo bytes without an approved publication",async()=>{
 const file=vi.fn();const service=front({facts:only<FrontPorts["facts"]>({companyBrand:async()=>company}),publishedBrand:async()=>null,file});
 expect(await service.storefrontLogo("acme","hotel")).toBeNull();expect(file).not.toHaveBeenCalled();expect(await service.frontCompanyBrand("acme","hotel")).toMatchObject({shortName:"Hotel",accentColor:"#3659c9",logoAttachmentId:"private-original"});
});
it("rejects unavailable or revoked Front app roles in company choices",async()=>{
 const choice={kind:"holding",holdingSlug:"acme",companies:[{id:"company",label:"Hotel"}]} as WorkspaceHoldingChoice;
 const service=createFrontQuickAccessService({workspaces:async()=>[choice],activeCompanies:async()=>[{id:"company",slug:"hotel"}],frontCompanyApp:async()=>null});expect(await service.frontCompanyChoices("pos")).toEqual([]);
});
it("renders icon decisions before delegating to the image provider",async()=>{
 const png=vi.fn<(svg:string)=>Promise<Uint8Array<ArrayBuffer>>>(async()=>new Uint8Array([1]));const service=createStorefrontIconService({base64:()=>"encoded",png});await service.storefrontAppIconPng({shortName:"&Hotel",accentColor:"invalid",app:"pms",size:100});expect(png.mock.calls[0][0]).toContain("&amp;");expect(png.mock.calls[0][0]).toContain("#3659c9");expect(png.mock.calls[0][0]).toContain("PMS");
});
const row=(id:string,key=id)=>({id,page_key:key});
function pages(rows:ReturnType<typeof row>[]){const read=vi.fn<(request:{descending:boolean;limit:number})=>Promise<typeof rows>>(async()=>rows);const service=createListPageReader({hash:value=>value,decode:JSON.parse,encode:JSON.stringify,invalidCursor:()=>error(422,"INVALID_CURSOR","restart"),rows:read});return {read,service};}
it("enforces cursor scope before issuing a repository read",async()=>{const {service,read}=pages([]);await expect(service({scope:"current",cursor:JSON.stringify({key:"k",id:"i",reverse:false,scope:"other"})})).rejects.toMatchObject({code:"INVALID_CURSOR"});expect(read).not.toHaveBeenCalled();});
it("creates scoped forward and reverse cursors across duplicate keys",async()=>{
 const {service,read}=pages([row("a","same"),row("b","same"),row("c","same")]);const first=await service({scope:"company",limit:2});expect(first.items.map(i=>i.id)).toEqual(["a","b"]);expect(first.previousCursor).toBeNull();expect(JSON.parse(first.nextCursor!)).toMatchObject({key:"same",id:"b",reverse:false});
 const back=await service({scope:"company",limit:2,cursor:JSON.stringify({...JSON.parse(first.nextCursor!),reverse:true})});expect(back.items.map(i=>i.id)).toEqual(["b","a"]);expect(read.mock.calls[1][0]).toMatchObject({descending:true,limit:3});
});
it("clamps safe page sizes and rejects oversized cursors without decoding",async()=>{const {service,read}=pages([]);await service({scope:null,limit:500});expect(read.mock.calls[0][0]).toMatchObject({limit:101});await expect(service({scope:null,cursor:"a".repeat(4097)})).rejects.toMatchObject({code:"INVALID_CURSOR"});expect(read).toHaveBeenCalledTimes(1);});
it("retains the staff projection's expected absence while exposing unexpected failures",async()=>{
 const base={actor:async()=>actor,prepare:async()=>{},settings:async()=>({levels:[]}),projects:async()=>[],base:()=>"/holdings/acme",expectedAbsence:(e:unknown)=>e instanceof ApiError};
 const expected=createStaffPageService({...base,staff:async()=>{throw error(404,"MISSING","staff absent");}});expect((await expected("acme")).staff).toBeNull();const failure=Error("database unavailable");await expect(createStaffPageService({...base,staff:async()=>{throw failure;}})("acme")).rejects.toBe(failure);
});
it("does not load unavailable application catalogue in a non-production navigation projection",async()=>{
 const availableApps=vi.fn();const service=createNavigationContextService({administration:async()=>({sections:[],manageOrganization:false,managePeople:false,owner:false,manageAiProviders:false}),prepare:async()=>{},base:()=>"/holdings/acme",production:false,availableApps,financeV2:()=>true,executiveVisible:async()=>false});expect(await service(actor)).toMatchObject({financeWorkspaceV2:true,executiveVisible:false});expect(availableApps).not.toHaveBeenCalled();
});
it("keeps Home read cursor scope and injected time consistent with the feed count",async()=>{const mark=vi.fn(async()=>{}),unread=vi.fn(async()=>3);const service=createNavigationCountService({now:()=>123,base:()=>"scope-base",mark,unread});await service.markHomeRead(actor);expect(mark).toHaveBeenCalledWith(actor,"scope-base",123);expect(await service.unreadHomeCount(actor,124)).toBe(3);expect(unread).toHaveBeenCalledWith(actor,"scope-base",124);});
function staff(overrides:Partial<StaffApiPorts>={}){return createStaffApiService(only<StaffApiPorts>({requireWorkContext:async()=>actor,prepare:async()=>{},now:()=>123,error,requestPublicOrigin:()=>"https://app.test.invalid",...overrides}));}
function request(path:string,method="GET",headers:Record<string,string>={}){return {request:new Request("https://app.test.invalid/api/"+path,{method,headers,...(method==="GET"?{}:{body:"{}"})}),context:{params:Promise.resolve({holdingSlug:"acme",path:path.split("/")})}};}
it("rejects staff-tasks shapes the native owner does not serve instead of reaching the retired application",async()=>{
 const r={request:new Request("https://app.test.invalid/api/staff-tasks/task/unknown"),context:{params:Promise.resolve({holdingSlug:"acme",path:["task","unknown"]})}};
 await expect(staff()("staff-tasks",r.request,r.context)).rejects.toMatchObject({status:404,code:"NOT_FOUND"});
});
it("rejects mutation origin and missing receipt key before dispatching owner commands",async()=>{for(const [headers,code] of [[{origin:"https://evil.invalid","Idempotency-Key":"key"},"ORIGIN_FORBIDDEN"],[{},"COMMAND_KEY_REQUIRED"]] as const){const r=request("notifications/n/read","POST",headers);await expect(staff()("staff",r.request,r.context)).rejects.toMatchObject({code});}});
it("marks only the current user's company notification through the owner port",async()=>{const notificationRead=vi.fn(async()=>{}),r=request("notifications/n/read","POST",{"Idempotency-Key":"key"});expect(await staff({markNotificationRead:notificationRead})("staff",r.request,r.context)).toEqual({id:"n"});expect(notificationRead).toHaveBeenCalledWith(actor,"n","key",123);});
it("guards approval queue projection with live company authority",async()=>{const r=request("pending");await expect(staff({companyAuthority:async()=>false})("approvals",r.request,r.context)).rejects.toMatchObject({code:"NOT_FOUND"});});
it("loads project ownership before projecting its members and tasks",async()=>{const order:string[]=[];const r=request("project");const service=staff({getProject:async()=>{order.push("project-authority");return {} as Awaited<ReturnType<StaffApiPorts["getProject"]>>;},facts:only<StaffApiPorts["facts"]>({projectMembers:async()=>{order.push("members");return {results:[]};}}),listTasks:async()=>{order.push("tasks");return [] as unknown as Awaited<ReturnType<StaffApiPorts["listTasks"]>>;}});await service("projects",r.request,r.context);expect(order).toEqual(["project-authority","members","tasks"]);});
it("keeps layout receipt replay inside the transaction and filters now-unavailable widgets",async()=>{
 const snapshot={personal:{schemaVersion:1,widgets:[{id:"current-profiles",columns:6,height:320,hidden:false},{id:"removed-widget",columns:6,height:320,hidden:false}]},organization:null,version:1,organizationVersion:0,canPublish:true};
 type LayoutPorts=Parameters<typeof createPageLayoutService<string>>[0];
 const transactionMock=vi.fn(async(action:(tx:PageLayoutUnit<string>)=>Promise<unknown>)=>action(only<PageLayoutUnit<string>>({lock:async()=>{},workGuards:()=>[],iamGuards:()=>[],clearAssertions:async()=>"clear",batch:async()=>{},receipt:async()=>({request_hash:"hash",result_json:JSON.stringify(snapshot)})})));
 const transaction=transactionMock as LayoutPorts["transaction"];
 const session={session:{user:{id:"user"},session:{id:"session"}}} as unknown as Awaited<ReturnType<LayoutPorts["currentSession"]>>;
 const service=createPageLayoutService<string>(only<LayoutPorts>({error,now:()=>123,hash:()=>"hash",currentSession:async()=>session,requireWorkContext:async()=>({...actor,role:"holding_owner"}),navigation:async()=>({workspaceBase:"/holdings/acme",scopeKind:"holding",role:"holding_owner",adminSections:["people","organization"]}),base:()=>"/holdings/acme",prepare:async()=>{},unit:()=>only<PageLayoutUnit<string>>({companyAuthority:async()=>false}),transaction}));
 const replay=await service("POST",async()=>({key:"key",input:{action:"save",expectedVersion:0,layout:{schemaVersion:1,widgets:[]}}}),"people-directory","acme");expect(replay).toMatchObject({canPublish:false,version:1});expect(replay.personal?.widgets.map(widget=>widget.id)).toEqual(["current-profiles"]);expect(transactionMock).toHaveBeenCalledOnce();
});

function flowSettingsPorts(overrides: Partial<FlowSettingsHubPorts> = {}) {
  return only<FlowSettingsHubPorts>({
    prepare: async () => undefined,
    access: async () => ({ sections: [], managePeople: false, manageOrganization: false, owner: false, manageAiProviders: false }),
    authority: async () => ({ departments: [], seats: [], history: [], policies: [], canAppointKinds: [], canPublishDepartmentIds: [] }),
    canManageLeave: async () => false,
    companyName: async () => null,
    ...overrides,
  });
}
it("keeps inaccessible Flow settings histories and readiness repositories unread", async () => {
  const result = await createFlowSettingsHubQuery(flowSettingsPorts())("history");
  expect(result).toMatchObject({ policyHistory: [], leavePolicies: [], configurationHistory: [], serviceOptions: null, canPublish: false, companyName: "Current Company" });
});
it("uses only visible department ids and preserves Flow history category order", async () => {
  const departments = vi.fn<FlowSettingsHubPorts["departmentHistory"]>(async () => []);
  const entry = (kind: string) => ({ title: kind, kind, version: 2, actor: "reviewer", at: 42 });
  const app = createFlowSettingsHubQuery(flowSettingsPorts({
    access: async () => ({ sections: [], managePeople: true, manageOrganization: true, owner: true, manageAiProviders: false }),
    authority: async () => ({ departments: [{ id: "visible-department", display_name: "Visible" }], seats: [], history: [], policies: [], canAppointKinds: [], canPublishDepartmentIds: ["visible-department"] }),
    departmentHistory: departments, canManageLeave: async () => true,
    serviceOptions: async () => only<Awaited<ReturnType<FlowSettingsHubPorts["serviceOptions"]>>>({ teams: [] }),
    leavePolicies: async () => [{ name: "Annual", version: 2, status: "active" }],
    leaveHistory: async () => [entry("Leave policy")], serviceHistory: async () => [entry("Service coverage")], spendingHistory: async () => [entry("Spending rules revision")],
    companyName: async () => "Scoped Company",
  }));
  const result = await app("history");
  expect(departments).toHaveBeenCalledExactlyOnceWith(["visible-department"]);
  expect(result.configurationHistory.map(row => row.kind)).toEqual(["Leave policy", "Service coverage", "Spending rules revision"]);
  expect(result.companyName).toBe("Scoped Company"); expect(result.canPublish).toBe(true);
});
it("does not request configuration history for the Flow templates tab", async () => {
  const app = createFlowSettingsHubQuery(flowSettingsPorts({
    access: async () => ({ sections: [], managePeople: false, manageOrganization: true, owner: false, manageAiProviders: false }),
  }));
  expect((await app("templates")).configurationHistory).toEqual([]);
});
it("prepares the Flow repository before evaluating current authority", async () => {
  const calls: string[] = [];
  const ports = flowSettingsPorts();
  await createFlowSettingsHubQuery({ ...ports, prepare: async () => { calls.push("prepare"); }, access: async () => { calls.push("access"); return ports.access(); }, authority: async () => { calls.push("authority"); return ports.authority(); } })("templates");
  expect(calls).toEqual(["prepare", "access", "authority"]);
});
it("denies request administration before reading request or route data", async () => {
  const app = createRequestAdministrationQuery(only<Parameters<typeof createRequestAdministrationQuery>[0]>({ prepare: async () => undefined, owner: async () => false }));
  expect(await app("private-request")).toBeNull(); expect(await app()).toBeNull();
});
const nativeSocialActor = { ...actor, authority: { sessionId: "session", revision: 1, assignmentVersion: 2 } };
const socialHeaders = new Headers({ host: "acme.example.test", cookie: "session=fixture" });
const socialOptions = { branches: [], audiences: [], projects: [] };

it("keeps single-post Home queries separate from feeds and personal schedule", async () => {
  vi.stubEnv("ERPX_NATIVE_COLLABORATION_CONFIG", JSON.stringify({ privateBaseUrl: "http://127.0.0.1:3105", timeoutMs: 1000 }));
  const post = { id: "post" };
  const request = vi.spyOn(nativeHttp, "nativeRequest").mockResolvedValue(Response.json({ data: {
    posts: [post], post, milestones: [], options: socialOptions, moderate: false, sourceOnly: false, initialDay: null,
  } }));
  try {
    await expect(nativeSocialPageDataSSR(nativeSocialActor, { postId: post.id, skipDay: true, skipMilestones: true }, socialHeaders))
      .resolves.toMatchObject({ posts: [post], post, milestones: [], initialDay: null });
    const url = request.mock.calls[0]![0];
    expect(url.pathname).toBe("/api/v1/holdings/acme/page");
    expect(Object.fromEntries(url.searchParams)).toEqual({ postId: "post", skipDay: "1", skipMilestones: "1" });
    expect(request).toHaveBeenCalledOnce();
  } finally { request.mockRestore(); vi.unstubAllEnvs(); }
});

it("recovers Home personal-summary failure without hiding either feed stream", async () => {
  vi.stubEnv("ERPX_NATIVE_COLLABORATION_CONFIG", JSON.stringify({ privateBaseUrl: "http://127.0.0.1:3105", timeoutMs: 1000 }));
  const posts = [{ id: "conversation" }], milestones = [{ id: "milestone" }];
  const request = vi.spyOn(nativeHttp, "nativeRequest").mockResolvedValue(Response.json({ data: {
    posts, milestones, options: socialOptions, moderate: true, sourceOnly: false, initialDay: null, post: null,
  } }));
  try {
    await expect(nativeSocialPageDataSSR(nativeSocialActor, { tag: "team" }, socialHeaders))
      .resolves.toMatchObject({ posts, milestones, initialDay: null, moderate: true });
    expect(Object.fromEntries(request.mock.calls[0]![0].searchParams)).toEqual({ tag: "team" });
    expect(request).toHaveBeenCalledOnce();
  } finally { request.mockRestore(); vi.unstubAllEnvs(); }
});

it("filters inactive request routing and loads resource candidates only for blocked equipment work", async () => {
  type Request = Awaited<ReturnType<Parameters<typeof createRequestAdministrationQuery>[0]["list"]>>[number];
  type Detail = Awaited<ReturnType<Parameters<typeof createRequestAdministrationQuery>[0]["detail"]>>;
  const requests = ([
    { id: "draft", kind: "equipment", state: "draft" },
    { id: "blocked-equipment", kind: "equipment", state: "awaiting_approval" },
    { id: "blocked-service", kind: "service", state: "received" },
    { id: "healthy-service", kind: "service", state: "received" },
  ] satisfies Pick<Request, "id" | "kind" | "state">[]).map(request => only<Request>(request));
  const detail = vi.fn<Parameters<typeof createRequestAdministrationQuery>[0]["detail"]>(async id => only<Detail>({ request: requests.find(request => request.id === id)!, blockedReason: id.startsWith("blocked-") ? "Coverage unavailable" : null }));
  const route = vi.fn<Parameters<typeof createRequestAdministrationQuery>[0]["route"]>(async () => ({ scope: { company_id: "company", branch_id: null, department_id: null }, steps: [], blockedReason: null }));
  const issues = await createRequestAdministrationQuery({ prepare: async () => undefined, owner: async () => true, list: async () => requests, detail, route })();
  expect(detail.mock.calls.map(([id]) => id)).toEqual(["blocked-equipment", "blocked-service", "healthy-service"]);
  expect(issues?.map(issue => issue.request.id)).toEqual(["blocked-equipment", "blocked-service"]);
  expect(route).toHaveBeenCalledTimes(1); expect(route.mock.calls[0][0]).toBe(requests[1]); expect(issues?.[1].route).toBeNull();
});
it("retains a specifically requested healthy routing record instead of requiring a blocker", async () => {
  type Detail = Awaited<ReturnType<Parameters<typeof createRequestAdministrationQuery>[0]["detail"]>>;
  const request = only<Detail["request"]>({ id: "selected-service", kind: "service", state: "received" });
  const detail = vi.fn<Parameters<typeof createRequestAdministrationQuery>[0]["detail"]>(async () => only<Detail>({ request, blockedReason: null }));
  const issues = await createRequestAdministrationQuery(only<Parameters<typeof createRequestAdministrationQuery>[0]>({ prepare: async () => undefined, owner: async () => true, detail }))("selected-service");
  expect(detail).toHaveBeenNthCalledWith(1, "selected-service"); expect(detail).toHaveBeenNthCalledWith(2, "selected-service");
  expect(issues?.[0].request).toBe(request); expect(issues?.[0].route).toBeNull();
});


import {readFileSync as frontRoleRead} from 'node:fs';
import {resolve as frontRoleResolve} from 'node:path';
import {createRequire as frontRoleRequire} from 'node:module';
import {errorResponse as frontRoleErrorResponse} from '@erpx/platform-runtime-server/public/http';
import {canonicalDestinationLinks as frontRoleLinks} from '@erpx/work-projection-ui/lib/destination-links';
type FrontRoleGet=(request:Request,context:{params:Promise<{holdingSlug:string;companySlug:string;app:string;path:string[]}>})=>Promise<Response>;
function actualFrontRoleGet(service:ReturnType<typeof front>){
 const require=frontRoleRequire(import.meta.url),ts=require('typescript') as typeof import('typescript'),source=frontRoleRead(frontRoleResolve("platform/workplace/src/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route.ts"),'utf8'),tree=ts.createSourceFile('actual-front-route.ts',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TS),declarations:import('typescript').FunctionDeclaration[]=[];ts.forEachChild(tree,node=>{if(ts.isFunctionDeclaration(node)&&node.name?.text==='GET')declarations.push(node);});expect(declarations).toHaveLength(1);const declaration=declarations[0];if(!declaration)throw Error('Actual Front GET missing');
 const code=ts.transpileModule(declaration.getText(tree).replace(/^export\s+/,''),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.None}}).outputText;
 const load=new Function('ports',`const {frontCompanyBrand,ensureFrontRole,ApiError,errorResponse,canonicalDestinationLinks,frontPmsAttachmentPaths}=ports;\n${code}\nreturn GET;`) as (ports:Record<string,unknown>)=>FrontRoleGet;
 // Only the exact roles branch is exercised. Real Front application authority,
 // canonical JSON and error adapters run; no other owner API is substituted.
 return load({frontCompanyBrand:async()=>({companyId:'company'}),ensureFrontRole:service.ensureFrontRole,ApiError,errorResponse:frontRoleErrorResponse,canonicalDestinationLinks:frontRoleLinks,frontPmsAttachmentPaths:new Set<string>()});
}
it.each(['pos','pms'] as const)('returns public current-user metadata from the original %s role owner without an IAM/session snapshot',async app=>{
 const accountAccess=vi.fn<FrontPorts['accountAccess']>(async()=>access),roles=vi.fn<FrontPorts['roles']>(async()=>new Map([['owner',{permissions:['pos.read','pms.read']}]])),service=front({accountAccess,roles}),get=actualFrontRoleGet(service),response=await get(new Request(`https://${app}-dev-erpx.jesadakorn.com/api/v1/front/acme/hotel/${app}/roles`,{headers:{'x-erpx-front-location':'holding'}}),{params:Promise.resolve({holdingSlug:'acme',companySlug:'hotel',app,path:['roles']})});
 expect(response.status).toBe(200);expect(response.headers.get('Cache-Control')).toBe('private, no-store');const body=await response.json();expect(body).toEqual({data:{valid:true,userId:access.userId,revision:selection.revision,assignmentVersion:selection.assignment_version,assignmentId:selection.assignment_id,companyId:'company'}});expect(Object.keys(body.data).sort()).toEqual(['assignmentId','assignmentVersion','companyId','revision','userId','valid']);expect(JSON.stringify(body)).not.toContain('session');expect(accountAccess).toHaveBeenCalledExactlyOnceWith({kind:'holding',holdingSlug:'acme'},{companyId:'company'});expect(roles).toHaveBeenCalledExactlyOnceWith('company',access.assignments.map(row=>row.role));
});
it.each(['revoked-session','revoked-role'] as const)('keeps the actual Front %s refusal before returning role identity metadata',async kind=>{
 const roles=vi.fn<FrontPorts['roles']>(async()=>new Map()),accountAccess=vi.fn<FrontPorts['accountAccess']>(async()=>{if(kind==='revoked-session')throw error(401,'SESSION_REVOKED','Current session is revoked.');return access;}),get=actualFrontRoleGet(front({accountAccess,roles})),response=await get(new Request('https://pos-dev-erpx.jesadakorn.com/api/v1/front/acme/hotel/pos/roles'),{params:Promise.resolve({holdingSlug:'acme',companySlug:'hotel',app:'pos',path:['roles']})}),body=await response.json();
 expect(response.status).toBe(kind==='revoked-session'?401:403);expect(body.error.code).toBe(kind==='revoked-session'?'SESSION_REVOKED':'FRONT_ACCESS_DENIED');expect(body.data).toBeUndefined();expect(accountAccess).toHaveBeenCalledExactlyOnceWith({kind:'holding',holdingSlug:'acme'},{companyId:'company'});if(kind==='revoked-session')expect(roles).not.toHaveBeenCalled();
});


it("timestamps the named Front role snapshot before current authority without repeating the native read", async () => {
 const order:string[]=[];
 let now=1000;
 const accountAccess=vi.fn<FrontPorts['accountAccess']>(async()=>{order.push('authority');now=1100;return access;}),roles=vi.fn<FrontPorts['roles']>(async()=>new Map([['owner',{permissions:['pos.read']}]])),select=vi.fn<FrontPorts['select']>();
 const result=await front({now:()=>{order.push('clock');return now;},accountAccess,roles,select}).ensureFrontRoleSnapshot('acme','company','pos','holding');
 expect(result.checkedAt).toBe(1000);expect(result.access).toBe(access);expect(result.selection).toBe(selection);expect(result.selected?.id).toBe(assignment.id);expect(result.options).toEqual([assignment]);
 expect(order[0]).toBe('clock');expect(order.indexOf('authority')).toBeGreaterThan(0);expect(accountAccess).toHaveBeenCalledExactlyOnceWith({kind:'holding',holdingSlug:'acme'},{companyId:'company'});expect(roles).toHaveBeenCalledExactlyOnceWith('company',['owner']);expect(select).not.toHaveBeenCalled();
});
it.each(['revoked-session','role-unavailable','company-mismatch'] as const)("retains the original %s refusal through the named Front role snapshot",async kind=>{
 const failure=error(401,'SESSION_REVOKED','Current session is revoked.'),accountAccess=vi.fn<FrontPorts['accountAccess']>(async()=>{if(kind==='revoked-session')throw failure;return kind==='company-mismatch'?{...access,scope:{...access.scope,companyId:'other'}}:access;}),roles=vi.fn<FrontPorts['roles']>(async()=>kind==='role-unavailable'?new Map():new Map([['owner',{permissions:['pos.read']}]]));
 const result=front({accountAccess,roles}).ensureFrontRoleSnapshot('acme','company','pos','holding');
 if(kind==='revoked-session')await expect(result).rejects.toBe(failure);else await expect(result).rejects.toMatchObject({code:kind==='company-mismatch'?'FRONT_NOT_FOUND':'FRONT_ACCESS_DENIED'});
 expect(accountAccess).toHaveBeenCalledTimes(1);if(kind==='revoked-session'||kind==='company-mismatch')expect(roles).not.toHaveBeenCalled();
});
