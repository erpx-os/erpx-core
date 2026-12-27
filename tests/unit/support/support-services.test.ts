import { describe, expect, it, vi } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { nativeApiPath } from "../../../scripts/local/native-api-proxy";
import { expandNativeApiPaths, loadNativeApiPaths } from "../../../scripts/local/native-api-paths";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { createValidateServiceScope } from "@erpx/support-server/application/service-access";
import { createServiceTeamHandlers, createResolveServiceTeam } from "@erpx/support-server/application/service-teams";
import { createServiceTeamOptions } from "@erpx/support-server/application/service-team-options";
import { type ServiceTeam } from "@erpx/support-server/domain/service-teams";
vi.mock("server-only", () => ({}));
const actor = { userId: "owner", companyId: "company", holdingId: "holding", branchId: null, departmentId: null, role: "holding_owner" } as WorkContext;
const scope = { company_id: "company", branch_id: "branch", department_id: "department" };
const team: ServiceTeam = { id: "team", company_id: "company", name: "Local team", active: 1, version: 4, configuration_json: "{}" };
describe("Support service team policy through typed ports", () => {
    it("rejects out-of-workspace locations before querying memberships", async () => { const member = vi.fn(async () => true); await expect(createValidateServiceScope({ error: (violation) => Object.assign(new Error(violation.message), violation), member, company: async () => true, branch: async () => true, department: async () => true })({ ...actor, branchId: "another" }, scope)).rejects.toMatchObject({ code: "REQUEST_SCOPE_FORBIDDEN" }); expect(member).not.toHaveBeenCalled(); });
    it("deduplicates current person principals before current-scope eligibility", async () => { const member = vi.fn(async () => true), handlers = await createServiceTeamHandlers({ members: async () => [{ user_id: "old", responsibility: "member", name: "Old" }, { user_id: "current", responsibility: "lead", name: "Current" }], principals: async () => new Map([["old", "current"]]), member })(scope, "team"); expect(handlers).toEqual([{ user_id: "current", responsibility: "lead", name: "Current" }]); expect(member).toHaveBeenCalledTimes(1); });
    it("keeps an unavailable local team as a blocker instead of falling back", async () => { const handlers = vi.fn(async () => []); expect(await createResolveServiceTeam({ teams: async () => [{ ...team, scope_kind: "department", scope_node_id: "department" }, { ...team, id: "fallback", scope_kind: "holding", scope_node_id: "company" }], handlers })(scope, "it")).toBeNull(); expect(handlers).toHaveBeenCalledTimes(1); expect(handlers).toHaveBeenCalledWith(scope, "team", undefined); });
    it("uses retained coverage for inactive teams without reading live coverage", async () => { const coverage = vi.fn(async () => []); const data = await createServiceTeamOptions({ owner: async () => true, nodes: async () => [], teams: async () => [{ ...team, active: 0, configuration_json: JSON.stringify({ name: "Support team", active: false, expectedVersion: 4, members: [{ userId: "lead", responsibility: "lead" }], coverage: [{ category: "it", scopeKind: "branch", scopeNodeId: "branch" }] }) }], members: async () => [], history: async () => [], handlers: async () => [], coverage })(actor); expect(data.teams[0].coverage).toEqual([{ category: "it", scope_kind: "branch", scope_node_id: "branch" }]); expect(coverage).not.toHaveBeenCalled(); });
});
import { createGetSupportTicket } from "@erpx/support-server/application/support";
import { createSupportEvidenceGuard } from "@erpx/support-server/application/support-evidence";
import type { SupportCommandPorts, SupportCommand, SupportMutation, SupportRow } from "@erpx/support-server/application/command";
const mutation: SupportMutation = { native: { guard: "current" } };
const ticket: SupportRow = { id: "ticket", status: "open", source_kind: "sales_order", created_by: actor.userId, owner_id: actor.userId, owner_eligible: 1, branch_id: "branch", department_id: null, version: 4 };
const policy = { calendar: { timezone: "Asia/Bangkok", weekdays: [1, 2, 3, 4, 5], opensAtMinute: 540, closesAtMinute: 1020, holidays: [] }, targetMinutes: 60, pauseWhileWaiting: true };
function runtime() { return { authorize: vi.fn(), error: (status: number, code: string, message: string) => Object.assign(new Error(message), { status, code }), now: vi.fn(() => Date.parse("2026-09-21T02:15:00Z")), replay: vi.fn<SupportCommandPorts["replay"]>(async () => null), commit: vi.fn(async (command: SupportCommand) => command.result) }; }
describe("Support ticket lifecycle through semantic ports", () => {
    it("rejects an inaccessible source after the scoped ticket query", async () => { const ports = { ...runtime(), ticket: async () => ticket, sourceVisible: async () => false }; await expect(createGetSupportTicket(ports)(actor, "ticket")).rejects.toMatchObject({ status: 404, code: "SUPPORT_TICKET_NOT_FOUND" }); });

});
describe("Support evidence ownership", () => {
    it("keeps Service-owned lifecycle and evidence changes out of Helpdesk while retaining readable evidence", async () => {
        const managed = { ...ticket, source_kind: "field_service" };
        const guard = vi.fn(async () => mutation), eligible = vi.fn(async () => true);
        await expect(createSupportEvidenceGuard({ ...runtime(), ticket: async () => managed, eligible, guard })(actor, "ticket", 4, "key")).rejects.toMatchObject({ code: "SOURCE_WORKSPACE_REQUIRED" });
        expect(guard).not.toHaveBeenCalled(); expect(eligible).not.toHaveBeenCalled();
        const { createNativeSupportReader } = await import("../../../modules/support/ui/src/adapters/server/native-support-read");
        const seen: string[] = [];
        const reader = createNativeSupportReader(JSON.stringify({ privateBaseUrl: "http://127.0.0.1:3105", timeoutMs: 1000, holdings: [{ origin: "https://acme.example.test", holdingSlug: "acme", holdingId: "h001" }] }), async (url: URL) => { seen.push(url.href); return new Response(JSON.stringify({ data: { items: [{ id: "retained" }], canChange: false, canShare: false } }), { status: 200, headers: { "content-type": "application/json" } }); });
        expect(await reader.evidence(new Headers({ host: "acme.example.test" }), "acme", "ticket")).toEqual({ items: [{ id: "retained" }], canChange: false, canShare: false });
        expect(seen).toEqual(["http://127.0.0.1:3105/api/v1/holdings/acme/support/evidence?id=ticket"]);
        expect(readFileSync(new URL("../../../modules/support/server/src/application/support-evidence.ts", import.meta.url), "utf8")).not.toContain("createSupportEvidence(");
    });
    it("freezes evidence as soon as resolution is proposed", async () => { const guard = vi.fn(async () => mutation); await expect(createSupportEvidenceGuard({ ...runtime(), ticket: async () => ({ ...ticket, status: "resolved" }), eligible: async () => true, guard })(actor, "ticket", 4, "key")).rejects.toMatchObject({ code: "SUPPORT_EVIDENCE_LOCKED" }); expect(guard).not.toHaveBeenCalled(); });
    it("checks current evidence eligibility before capturing transaction guards", async () => { const guard = vi.fn(async () => mutation); await expect(createSupportEvidenceGuard({ ...runtime(), ticket: async () => ticket, eligible: async () => false, guard })(actor, "ticket", 4, "key")).rejects.toMatchObject({ code: "SUPPORT_EVIDENCE_ASSIGNMENT" }); expect(guard).not.toHaveBeenCalled(); });
    it("makes retained evidence read-only when rollback mode is active", async () => { const composition = readFileSync(new URL("../../../platform/composition/src/support_ticket_read.rs", import.meta.url), "utf8"); expect(composition).toContain("!attachments_read_only()"); expect(composition).toContain('source_kind != "field_service"'); });
});
describe("Temporary Support capability lifecycle retired to the native session owner", () => {
    const srcText = (name: string) => readFileSync(new URL(`../../../modules/support/server/src/${name}`, import.meta.url), "utf8");
    it("removes the TS workspace and session-context factories", () => {
        expect(srcText("application/support.ts")).not.toContain("createSupportWorkspace");
        expect(existsSync(new URL("../../../modules/support/server/src/application/support-sessions.ts", import.meta.url))).toBe(false);
        expect(existsSync(new URL("../../../modules/support/server/src/application/support-sla.ts", import.meta.url))).toBe(false);
    });
    it("removes the TS session projection and action schemas from the domain", () => {
        const domain = srcText("domain/support-sessions.ts");
        expect(domain).not.toContain("supportSessionActionSchema");
        expect(domain).not.toContain("supportSessionRequestSchema");
        expect(domain).not.toContain("export function supportSessionProjection");
        expect(domain).not.toContain("export type SupportSession =");
    });
});
import { createSupportTicketSourceGuards } from "@erpx/support-server/application/support";
describe("Support source transaction composition", () => {
    it("retains current-ticket guards without reading an absent origin", async () => { const source = vi.fn(async () => { throw new Error("unused"); }), origin = vi.fn(async () => mutation), combine = vi.fn(() => mutation); expect(await createSupportTicketSourceGuards({ ticket: async () => ticket, current: async () => mutation, source, origin, combine })(actor, "key", "ticket", 4, "handoff")).toBe(mutation); expect(source).not.toHaveBeenCalled(); expect(combine).not.toHaveBeenCalled(); });
    it("checks source-origin availability after the current ticket before composing guards", async () => { const calls: string[] = [], current = vi.fn(async () => { calls.push("current"); return mutation; }), source = vi.fn(async () => { calls.push("origin"); throw new Error("source is unavailable"); }), combine = vi.fn(() => mutation); await expect(createSupportTicketSourceGuards({ ticket: async () => ({ ...ticket, source_record_json: JSON.stringify({ kind: "asset", id: "asset" }) }), current, source, origin: async () => mutation, combine })(actor, "key", "ticket", 4, "handoff")).rejects.toThrow("source is unavailable"); expect(calls).toEqual(["current", "origin"]); expect(combine).not.toHaveBeenCalled(); });
});


// New Support-only Customer Portal callers. Original owner/controller functions
// run with explicit request ports; real React SSR and native Response/workFetch.
// These bounded checks do not claim a mounted browser or native IAM acceptance.
import {afterEach} from 'vitest';
import * as React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {createSupportPortalCommands,readSupportPortal,validSupportPortalWorkspace,type SupportPortalSource} from '@erpx/support-ui/lib/ticket-portal-command';
import {workFetch} from '@erpx/work-projection-ui/lib/work-fetch';
import {setContextSwitching} from '@erpx/work-projection-ui/lib/context-switch';
import {SupportTicketPortalSetup,supportPortalRequest} from '@erpx/support-ui/components/ticket-portal';
import {supportTicketPortalPrepareSchema,supportTicketPortalDecisionSchema,supportTicketPortalResponseSchema,supportTicketPortalSelectionSchema,type SupportTicketPortalWorkspace} from '@erpx/support-server/domain/ticket-portal';
const portalBase='/holdings/acme',portalContext='a'.repeat(64),portalPrepare={ticketId:'ticket',ticketVersion:4,customerName:'Actual recipient',email:'recipient@example.test',subject:'Approved public subject',summary:'Only the approved customer-facing summary',expiresAt:1900000000000,reason:'Explicit customer access review'};
function portalView(id='binding'):SupportTicketPortalWorkspace{return{companyId:'company',schemaAvailable:true,available:true,contextKey:portalContext,canPrepare:true,ticket:{id:'ticket',version:4,title:'Internal case title',status:'open',sourceKind:'general'},bindings:[{id,ticketId:'ticket',ticketVersion:4,customerName:portalPrepare.customerName,email:portalPrepare.email,subject:portalPrepare.subject,summary:portalPrepare.summary,expiresAt:portalPrepare.expiresAt,status:'draft',version:1,canApprove:false,canReject:false,canRevoke:false,canRespond:false,response:null,acknowledgedAt:null}]};}
function supportPortalBrowser(){const node={isConnected:true,dataset:{workUser:'manager',workRevision:'1',workCompany:'company',workAssignment:'support-role',workStale:'false'}},surface=Object.assign(new EventTarget(),{location:{origin:'https://helpdesk.example.test'}}),events:CustomEvent[]=[];let boundary:typeof node|null=node,edit='original-edit';const form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement;for(const name of ['erpx:record-command-saved','erpx:work-changed'])surface.addEventListener(name,event=>events.push(event as CustomEvent));vi.stubGlobal('window',surface);vi.stubGlobal('document',{documentElement:{dataset:{}},querySelector:(selector:string)=>selector==='[data-work-revision]'?boundary:null,activeElement:{closest:()=>form}});setContextSwitching(false);const source:SupportPortalSource={base:portalBase,companyId:'company',contextKey:portalContext,ticketId:'ticket',ticketVersion:4,bindingId:null,bindingVersion:null,responseVersion:0};return{node,events,source,form,newer:()=>{edit='newer-edit';},remove:()=>{boundary=null;},restore:()=>{boundary=node;}};}
afterEach(()=>{if(typeof document!=='undefined')setContextSwitching(false);vi.unstubAllGlobals();});
function portalTransport(calls:{method:string;body:BodyInit|null|undefined;key:string|null}[],post?:(key:string)=>Response){return vi.fn<(input:RequestInfo|URL,init?:RequestInit)=>Promise<Response>>(async(_url,init)=>{const method=init?.method??'GET',key=new Headers(init?.headers).get('Idempotency-Key');calls.push({method,body:init?.body,key});return method==='POST'?(post?.(key!)??Response.json({data:{id:`support-portal-${key}`,status:'draft',version:1}})):Response.json({data:portalView(`support-portal-${calls.find(call=>call.method==='POST')!.key}`)});});}
it('the actual Support form builds only the selected native ticket and explicit public fields for the real strict owner schemas',()=>{const fields={customerName:portalPrepare.customerName,email:'RECIPIENT@example.test',subject:portalPrepare.subject,summary:portalPrepare.summary,reason:portalPrepare.reason,ticketId:'forged-ticket',ticketVersion:'9',expiresLocal:'Displayed local time'},request=supportPortalRequest('prepare',fields,portalView(),undefined,String(portalPrepare.expiresAt));expect(request.kind).toBe('prepare');expect(supportTicketPortalPrepareSchema.parse(request.body)).toEqual(portalPrepare);expect(()=>supportPortalRequest('prepare',{},portalView(),undefined,'not-an-instant')).toThrow('valid access expiry');expect(supportTicketPortalPrepareSchema.safeParse({...request.body,privateNotes:'not permitted'}).success).toBe(false);});
it('the actual approval and publication payloads capture their owner editions without approving or closing the staff ticket',()=>{const view=portalView();view.bindings[0].version=3;view.bindings[0].response={id:'reply',version:2,message:'Prior public response',publishedAt:100};expect(supportPortalRequest('approve',{reason:'Independent actual review'},view,'binding')).toEqual({kind:'decision',bindingId:'binding',body:supportTicketPortalDecisionSchema.parse({expectedVersion:3,action:'approve',reason:'Independent actual review'})});expect(supportPortalRequest('response',{message:'Explicit shared response',reason:'Independent actual publication'},view,'binding')).toEqual({kind:'response',bindingId:'binding',body:supportTicketPortalResponseSchema.parse({expectedBindingVersion:3,expectedResponseVersion:2,message:'Explicit shared response',reason:'Independent actual publication'})});});
it('real Support setup SSR keeps binding reviews and authorized-case handoff while making no initial GET or private-summary copy',()=>{const fetcher=vi.fn();vi.stubGlobal('fetch',fetcher);const view=portalView(),html=renderToStaticMarkup(React.createElement(SupportTicketPortalSetup,{base:portalBase,initial:view,bindingId:'binding'}));expect(html).toContain('Choose a Helpdesk case');expect(html).toContain('/customers-sales/customers/service/portal/binding');expect(html).toContain('Approved public subject');expect(html).not.toContain('Approve customer ticket access</button>');expect(html).not.toContain('Publish a customer response</button>');expect(html).not.toContain('value="Internal case title"');expect(fetcher).not.toHaveBeenCalled();});
it('real Support SSR follows action-specific current owner flags without discovering unavailable actions',()=>{const view=portalView();view.bindings[0].canReject=true;const html=renderToStaticMarkup(React.createElement(SupportTicketPortalSetup,{base:portalBase,initial:view,bindingId:'binding'}));expect(html).toContain('Reject customer ticket access</button>');expect(html).not.toContain('Approve customer ticket access</button>');expect(html).not.toContain('Publish a customer response</button>');});
it.each(['role','stale','removed boundary','generation','source'] as const)('real staff command waits for original native JSON and retains body/key after late %s',async change=>{const c=supportPortalBrowser(),commands=createSupportPortalCommands(()=>c.source,workFetch),calls:{method:string;body:BodyInit|null|undefined;key:string|null}[]=[];let start!:()=>void,release!:()=>void;const reading=new Promise<void>(resolve=>{start=resolve;}),ready=new Promise<void>(resolve=>{release=resolve;});class OriginalBody extends Response{override async json(){start();await ready;return super.json();}}vi.stubGlobal('fetch',portalTransport(calls,key=>calls.filter(value=>value.method==='POST').length===1?new OriginalBody(JSON.stringify({data:{id:`support-portal-${key}`,status:'draft',version:1}})):Response.json({data:{id:`support-portal-${key}`,status:'draft',version:1}})));const request=commands.submit({kind:'prepare',body:portalPrepare},{form:c.form,formEditVersion:'original-edit'});const rejected=expect(request).rejects.toThrow();try{await reading;expect(c.events).toEqual([]);if(change==='role')c.node.dataset.workRevision='2';else if(change==='stale')c.node.dataset.workStale='true';else if(change==='removed boundary')c.remove();else if(change==='generation'){setContextSwitching(true);setContextSwitching(false);}else c.source.contextKey='b'.repeat(64);release();await rejected;}finally{release();}expect(commands.pending()).toBe(true);expect(calls).toHaveLength(1);expect(c.events).toEqual([]);c.node.dataset.workRevision='1';c.node.dataset.workStale='false';c.restore();c.source.contextKey=portalContext;c.newer();const outcome=await commands.retry();expect(outcome.unchanged()).toBe(false);expect(outcome.acknowledge()).toBe(true);expect(outcome.acknowledge()).toBe(false);expect(calls[1]).toEqual(calls[0]);expect(calls[2].method).toBe('GET');expect(c.events.map(event=>event.type)).toEqual(['erpx:record-command-saved','erpx:work-changed']);expect(c.events[0].detail).toEqual({form:c.form,formEditVersion:'original-edit'});expect(commands.pending()).toBe(false);});
it('a valid staff receipt followed by an unreadable current binding retains its original request through a later 4xx and exact recovery',async()=>{const c=supportPortalBrowser(),commands=createSupportPortalCommands(()=>c.source),calls:{key:string|null;body:BodyInit|null|undefined}[]=[];let posts=0,gets=0;vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{if(init?.method==='POST'){const key=new Headers(init.headers).get('Idempotency-Key');calls.push({key,body:init.body});return ++posts===2?Response.json({error:{message:'Later authority refused'}},{status:403}):Response.json({data:{id:`support-portal-${key}`,status:'draft',version:1}});}if(!gets++)throw Error('Current owner GET failed');return Response.json({data:portalView(`support-portal-${calls[0].key}`)});});await expect(commands.submit({kind:'prepare',body:portalPrepare})).rejects.toThrow('Current owner GET failed');expect(commands.applied()).toBe(true);await expect(commands.retry()).rejects.toThrow('Later authority refused');expect(commands.pending()).toBe(true);expect(c.events).toEqual([]);const outcome=await commands.retry();expect(outcome.acknowledge()).toBe(true);expect(calls[2]).toEqual(calls[0]);expect(c.events.map(value=>value.type)).toEqual(['erpx:work-changed']);});
it('malformed/foreign native receipts keep the staff key and reject newer commands; a fresh definitive rejection is releasable',async()=>{const c=supportPortalBrowser(),commands=createSupportPortalCommands(()=>c.source),calls:{method:string;body:BodyInit|null|undefined;key:string|null}[]=[];vi.stubGlobal('fetch',portalTransport(calls,()=>Response.json({data:{id:'another-binding',status:'draft',version:1}})));await expect(commands.submit({kind:'prepare',body:portalPrepare})).rejects.toThrow('incomplete');expect(commands.pending()).toBe(true);expect(()=>commands.submit({kind:'prepare',body:{...portalPrepare,summary:'Newer unsent summary'}})).toThrow('newer draft is retained');expect(c.events).toEqual([]);const fresh=createSupportPortalCommands(()=>c.source);vi.stubGlobal('fetch',async()=>Response.json({error:{message:'Reviewed rejection'}},{status:422}));await expect(fresh.submit({kind:'prepare',body:portalPrepare})).rejects.toThrow('Reviewed rejection');expect(fresh.pending()).toBe(false);});
it('initial stale work refuses a staff POST and no-data workspace decoding refuses malformed/foreign owners',async()=>{const c=supportPortalBrowser(),fetcher=vi.fn();vi.stubGlobal('fetch',fetcher);c.node.dataset.workStale='true';const commands=createSupportPortalCommands(()=>c.source);await expect(commands.submit({kind:'prepare',body:portalPrepare})).rejects.toThrow('account, Company or role');expect(fetcher).not.toHaveBeenCalled();expect(commands.pending()).toBe(false);expect(validSupportPortalWorkspace(portalView(),'another-company')).toBe(false);expect(validSupportPortalWorkspace({...portalView(),bindings:[{...portalView().bindings[0],version:'1'}]},'company')).toBe(false);expect(validSupportPortalWorkspace({...portalView(),available:false},'company')).toBe(false);});
it('staff current-owner reads recheck after delayed original JSON before publishing current bindings',async()=>{const c=supportPortalBrowser();let start!:()=>void,release!:()=>void;const reading=new Promise<void>(resolve=>{start=resolve;}),ready=new Promise<void>(resolve=>{release=resolve;});class OriginalBody extends Response{override async json(){start();await ready;return super.json();}}vi.stubGlobal('fetch',async()=>new OriginalBody(JSON.stringify({data:portalView()})));const read=readSupportPortal(()=>c.source,{bindingId:'binding'}),rejected=expect(read).rejects.toThrow();try{await reading;c.source.companyId='other';release();await rejected;}finally{release();}expect(c.events).toEqual([]);});
async function supportRoute(file:string,ports:Record<string,unknown>){const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),source=await readFile(new URL('../../../'+file,import.meta.url),'utf8'),tree=ts.createSourceFile(file,source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),body=tree.statements.filter(node=>!ts.isImportDeclaration(node)).map(node=>node.getText(tree)).join('\n'),emitted=ts.transpileModule(body,{compilerOptions:{esModuleInterop: false, target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.React}}).outputText,exports:Record<string,unknown>={};new Function('exports',...Object.keys(ports),emitted)(exports,...Object.values(ports));return exports;}
function nativeSupportPagePorts(data:unknown,evidence:unknown={items:[]}){vi.stubEnv('ERPX_NATIVE_SUPPORT_READ_CONFIG','test-support-read');class TestApiError extends Error{readonly status:number;readonly code:string;constructor(status:number,code:string,message:string){super(message);this.status=status;this.code=code;}}return{ApiError:TestApiError,headers:async()=>new Headers(),currentSession:async()=>({requestHeaders:new Headers()}),createNativeSupportReader:()=>({detail:async()=>data,evidence:async()=>evidence})};}
afterEach(()=>vi.unstubAllEnvs());
it('dedicated staff pages use only the native ticket-portal SSR read and exact empty parallel slots',async()=>{
    const view=portalView();
    const workspace=vi.fn(async()=>view),binding=vi.fn(async()=>view),Component=()=>null;
    const ports={React,requireWorkContext:async()=>actor,currentSession:async()=>({requestHeaders:new Headers()}),supportTicketPortalSelectionSchema,publicScope:(value:WorkContext)=>value,workspaceBase:()=>portalBase,...nativeSupportPagePorts(view),createNativeSupportTicketPortal:()=>({workspace,binding}),pageError:(error:unknown)=>{throw error;},SupportTicketPortalSetup:Component};
    const root=await supportRoute("modules/support/ui/src/routes/holdings/[holdingSlug]/customers-sales/customers/service/portal/page.tsx",ports);
    const Page=root.default as (p:{params:Promise<{holdingSlug:string}>;searchParams:Promise<Record<string,string>>})=>Promise<React.ReactElement>;
    await Page({params:Promise.resolve({holdingSlug:'acme'}),searchParams:Promise.resolve({})});
    expect(workspace).toHaveBeenCalledExactlyOnceWith(expect.any(Headers),'acme','');
    workspace.mockClear();
    const element=await Page({params:Promise.resolve({holdingSlug:'acme'}),searchParams:Promise.resolve({ticketId:'ticket'})});
    expect(workspace).toHaveBeenCalledExactlyOnceWith(expect.any(Headers),'acme','?ticketId=ticket');
    expect(element.props).toMatchObject({base:portalBase,initial:view});
    const bindingRoot=await supportRoute("modules/support/ui/src/routes/holdings/[holdingSlug]/customers-sales/customers/service/portal/[bindingId]/page.tsx",ports);
    const BindingPage=bindingRoot.default as (p:{params:Promise<{holdingSlug:string;bindingId:string}>})=>Promise<React.ReactElement>;
    const bindingElement=await BindingPage({params:Promise.resolve({holdingSlug:'acme',bindingId:'binding'})});
    expect(binding).toHaveBeenCalledExactlyOnceWith(expect.any(Headers),'acme','binding');
    expect(bindingElement.props).toMatchObject({base:portalBase,initial:view,bindingId:'binding'});
    for(const path of ["modules/support/ui/src/routes/holdings/[holdingSlug]/@record/customers-sales/customers/service/portal/page.tsx","modules/support/ui/src/routes/holdings/[holdingSlug]/@record/customers-sales/customers/service/portal/[bindingId]/page.tsx"]){const slot=await supportRoute(path,{});expect((slot.default as ()=>null)()).toBeNull();}
    vi.unstubAllEnvs();
    await expect(Page({params:Promise.resolve({holdingSlug:'acme'}),searchParams:Promise.resolve({ticketId:'ticket'})})).rejects.toMatchObject({status:503,code:'NATIVE_SUPPORT_READ_UNAVAILABLE'});
    await expect(BindingPage({params:Promise.resolve({holdingSlug:'acme',bindingId:'binding'})})).rejects.toMatchObject({status:503,code:'NATIVE_SUPPORT_READ_UNAVAILABLE'});
    expect(workspace).toHaveBeenCalledTimes(1);expect(binding).toHaveBeenCalledTimes(1);
});

async function actualSupportPortalSubmit(){const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),source=await readFile(new URL("../../../modules/support/ui/src/components/ticket-portal.tsx",import.meta.url),'utf8'),tree=ts.createSourceFile('actual-support-portal.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),component=tree.statements.find(node=>ts.isFunctionDeclaration(node)&&node.name?.text==='SupportTicketPortalSetup');if(!component||!ts.isFunctionDeclaration(component)||!component.body)throw Error('Original Support owner required');const submit=component.body.statements.find(node=>ts.isFunctionDeclaration(node)&&node.name?.text==='submit');let drawer:import('typescript').JsxElement|undefined;const visit=(node:import('typescript').Node)=>{if(ts.isJsxElement(node)&&node.openingElement.tagName.getText(tree)==='DraftFormDrawer')drawer=node;ts.forEachChild(node,visit);};visit(component);if(!submit||!drawer)throw Error('Original submit/drawer required');const c=supportPortalBrowser(),view=portalView(),commands=createSupportPortalCommands(()=>c.source),state={busy:false,uncertain:false,error:'',notice:null as {owner:string;text:string;bindingId:string}|null,open:true,refreshed:null as unknown},fields:Record<string,string>={customerName:portalPrepare.customerName,email:portalPrepare.email,subject:portalPrepare.subject,summary:portalPrepare.summary,reason:portalPrepare.reason},revision={current:0},setter=(key:keyof typeof state)=>(value:unknown)=>Object.assign(state,{[key]:value}),compile=(text:string)=>ts.transpileModule(text,{compilerOptions:{esModuleInterop: false, target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.React}}).outputText;
 class SubmittedFormData extends FormData{constructor(target:unknown){super();if(target!==c.form)throw Error('Original form required');this.set('expiresAt',String(portalPrepare.expiresAt));}}
 const identity=(source:SupportPortalSource)=>JSON.stringify([source.base,source.companyId,source.ticketId,source.bindingId]),ports={busyRef:{current:false},setBusy:setter('busy'),setError:setter('error'),setNotice:setter('notice'),revision,owner:identity,current:c.source,mode:'prepare',allowed:true,commands:{current:commands},supportPortalRequest,fields,effective:{base:portalBase,view},FormData:SubmittedFormData,setRefreshed:setter('refreshed'),setUncertain:setter('uncertain'),base:portalBase,initial:view,setFields:(value:Record<string,string>)=>{for(const key of Object.keys(fields))delete fields[key];Object.assign(fields,value);},setOpen:setter('open'),live:{current:c.source}},run=new Function(...Object.keys(ports),compile(`${submit.getText(tree)}\nreturn submit;`))(...Object.values(ports)) as (form:HTMLFormElement,retry?:boolean)=>Promise<void>;
 const passthrough=(props:{children?:React.ReactNode})=>React.createElement('div',{},props.children);
 return{...c,commands,state,fields,revision,run:()=>run(c.form),retry:()=>run(c.form,true),newer(){c.newer();fields.summary='Newer unsent public summary';revision.current++;},drawerHtml(){const saved=state.notice,savedLink=saved?React.createElement('a',{href:`${portalBase}/customers-sales/customers/service/portal/${saved.bindingId}`},'Open saved customer access'):null,renderPorts={React,t:(_thai:string,english:string)=>english,...state,mode:'prepare',titles:{prepare:'Request verified customer ticket access'},dirty:true,changed:false,sameOwner:true,allowed:true,view,binding:undefined,fields,change:()=>{},base:portalBase,bindingId:undefined,form:{current:c.form},submit:run,setOpen:setter('open'),discard:()=>{},setSeed:()=>{},saved,savedLink,permitted:()=>true,DraftFormDrawer:passthrough,InlineNotice:passthrough,SupportTicketPortalFields:passthrough,Button:(props:{children?:React.ReactNode;disabled?:boolean;type?:'submit'|'button'})=>React.createElement('button',{disabled:props.disabled,type:props.type},props.children)},render=new Function(...Object.keys(renderPorts),compile(`return (${drawer!.getText(tree)});`))(...Object.values(renderPorts)) as React.ReactNode;return renderToStaticMarkup(render);}};
}
it('actual staff submit and open drawer recover the original request, retain newer summary and expose the exact saved binding inside the drawer',async()=>{const c=await actualSupportPortalSubmit(),calls:{method:string;body:BodyInit|null|undefined;key:string|null}[]=[];vi.stubGlobal('fetch',portalTransport(calls, key=>{if(calls.filter(call=>call.method==='POST').length===1)throw Error('Original native reply lost');return Response.json({data:{id:`support-portal-${key}`,status:'draft',version:1}});}));await c.run();expect(c.state.uncertain).toBe(true);expect(c.drawerHtml()).toContain('Retry original Portal request');c.newer();await c.retry();expect(calls[1]).toEqual(calls[0]);expect(c.fields.summary).toBe('Newer unsent public summary');expect(c.state.open).toBe(true);expect(c.state.notice?.bindingId).toBe(`support-portal-${calls[0].key}`);expect(c.drawerHtml()).toContain('Open saved customer access');expect(c.drawerHtml()).toContain('Your newer draft remains.');expect(c.events[0].detail.formEditVersion).toBe('original-edit');});

it.each([false,true])('actual original Helpdesk detail preserves the no-addon workflow and displays only its owner-proven optional Portal handoff=%s',async permitted=>{
    const data={row:{id:'ticket',title:'Original internal case',issue:'Private staff issue',status:'open',version:4,source_kind:'general',owner_eligible:1,reviewer_count:1},canManage:true,managedInFieldService:false,canReadOrder:false,incidents:[],history:[],slaClock:null,slaPolicies:[]};
    const workspace=vi.fn(async()=>permitted?{available:true,canPrepare:true,ticket:{id:'ticket'}}:{available:false,canPrepare:false,ticket:null});
    const nil=()=>null;
    const route=await supportRoute("platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/support/[id]/screen.tsx",{React,requireWorkContext:async()=>actor,publicScope:(value:WorkContext)=>value,workspaceBase:()=>portalBase,...nativeSupportPagePorts(data),createNativeSupportTicketPortal:()=>({workspace}),pageError:(error:unknown)=>{throw error;},canonicalUiHref:(href:string)=>href,Link:'a',WorkspaceLink:'a',PageContent:'main',Card:'section',InlineNotice:'p',TimeText:nil,SupportSlaConsole:nil,SupportEvidenceConsole:nil,SupportConsole:nil});
    const Page=route.default as (p:{params:Promise<{holdingSlug:string;id:string}>})=>Promise<React.ReactNode>;
    const html=renderToStaticMarkup(await Page({params:Promise.resolve({holdingSlug:'acme',id:'ticket'})}));
    expect(html).toContain('Original internal case');expect(html).toContain('Private staff issue');
    expect(html.includes('Prepare verified customer ticket access')).toBe(permitted);
    if(permitted)expect(html).toContain('/customers-sales/customers/service/portal?ticketId=ticket');
    expect(workspace).toHaveBeenCalledExactlyOnceWith(expect.any(Headers),'acme','?ticketId=ticket');
});
it('actual original Helpdesk detail treats a native Portal 403 as no handoff without failing the case',async()=>{
    const data={row:{id:'ticket',title:'Original internal case',issue:'Private staff issue',status:'open',version:4,source_kind:'general',owner_eligible:1,reviewer_count:1},canManage:true,managedInFieldService:false,canReadOrder:false,incidents:[],history:[],slaClock:null,slaPolicies:[]};
    const pagePorts=nativeSupportPagePorts(data);
    const workspace=vi.fn(async()=>{throw new pagePorts.ApiError(403,'SUPPORT_PORTAL_FORBIDDEN','Forbidden');});
    const nil=()=>null;
    const route=await supportRoute("platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/support/[id]/screen.tsx",{React,requireWorkContext:async()=>actor,publicScope:(value:WorkContext)=>value,workspaceBase:()=>portalBase,...pagePorts,createNativeSupportTicketPortal:()=>({workspace}),pageError:(error:unknown)=>{throw error;},canonicalUiHref:(href:string)=>href,Link:'a',WorkspaceLink:'a',PageContent:'main',Card:'section',InlineNotice:'p',TimeText:nil,SupportSlaConsole:nil,SupportEvidenceConsole:nil,SupportConsole:nil});
    const Page=route.default as (p:{params:Promise<{holdingSlug:string;id:string}>})=>Promise<React.ReactNode>;
    const html=renderToStaticMarkup(await Page({params:Promise.resolve({holdingSlug:'acme',id:'ticket'})}));
    expect(html).toContain('Original internal case');expect(html).not.toContain('Prepare verified customer ticket access');
    expect(workspace).toHaveBeenCalledExactlyOnceWith(expect.any(Headers),'acme','?ticketId=ticket');
});
it('the original Field Service-managed case does not ask the optional Helpdesk Portal owner or expose a wrong-source action',async()=>{const workspace=vi.fn(async()=>({available:true,canPrepare:true,ticket:{id:'ticket'}})),nil=()=>null,route=await supportRoute("platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/support/[id]/screen.tsx",{React,requireWorkContext:async()=>actor,publicScope:(value:WorkContext)=>value,workspaceBase:()=>portalBase,...nativeSupportPagePorts({row:{id:'ticket',title:'Service-owned case',issue:'Original private issue',status:'open',version:4,source_kind:'field_service'},canManage:true,managedInFieldService:true,canReadOrder:false,incidents:[],history:[],slaClock:null,slaPolicies:[]}),createNativeSupportTicketPortal:()=>({workspace}),pageError:(error:unknown)=>{throw error;},canonicalUiHref:(href:string)=>href,Link:'a',WorkspaceLink:'a',PageContent:'main',Card:'section',InlineNotice:'p',TimeText:nil,SupportSlaConsole:nil,SupportEvidenceConsole:nil,SupportConsole:nil}),Page=route.default as (p:{params:Promise<{holdingSlug:string;id:string}>})=>Promise<React.ReactNode>,html=renderToStaticMarkup(await Page({params:Promise.resolve({holdingSlug:'acme',id:'ticket'})}));expect(html).toContain('Service-owned case');expect(html).not.toContain('Prepare verified customer ticket access');expect(workspace).not.toHaveBeenCalled();});


// Run the original Support presenter with a real-shaped Service intake row:
// migration1048 captures service_order_id, while source_record_json/order_id
// remain null. Named visibility is an explicit original owner reader port.
async function actualServiceTicketHandoff(source:Awaited<ReturnType<typeof import("@erpx/records-server/public/source-record-policy")['visibleSourceRecord']>>,options:{orderId?:string|null;managed?:boolean;fail?:Error}={}){const nativeId='service-order-actual-key',read=vi.fn(async()=>{if(options.fail)throw options.fail;return source;}),nil=()=>null,data={row:{id:'ticket-intake',title:'Original Service intake',issue:'Original visit issue',status:'open',version:3,source_kind:options.managed===false?'general':'field_service',service_order_id:options.orderId===undefined?nativeId:options.orderId,service_order_version:2,source_record_json:null,order_id:null,owner_eligible:1},managedInFieldService:options.managed!==false,canManage:false,canReadOrder:false,incidents:[],history:[],slaClock:null,slaPolicies:[]},route=await supportRoute("platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/support/[id]/screen.tsx",{React,requireWorkContext:async()=>actor,publicScope:(value:WorkContext)=>value,workspaceBase:()=>portalBase,...nativeSupportPagePorts(data),visibleSourceRecord:read,createNativeSupportTicketPortal:()=>({workspace:vi.fn(async()=>({available:false,canPrepare:false,ticket:null}))}),pageError:(error:unknown)=>{throw error;},canonicalUiHref:(href:string)=>href,Link:'a',WorkspaceLink:'a',PageContent:'main',Card:'section',InlineNotice:'p',TimeText:nil,SupportSlaConsole:nil,SupportEvidenceConsole:nil,SupportConsole:nil}),Page=route.default as (p:{params:Promise<{holdingSlug:string;id:string}>})=>Promise<React.ReactNode>;return{nativeId,read,render:async()=>renderToStaticMarkup(await Page({params:Promise.resolve({holdingSlug:'acme',id:'ticket-intake'})}))};}
const readableServiceVisit={kind:'field_service_order' as const,id:'service-order-actual-key',version:7,href:'/field-service/service-order-actual-key',label:'Field service order · Actual original visit',title:'Actual original visit',companyId:'company',branchId:'branch',departmentId:null,status:'scheduled'};
it('actual Service-owned Support ticket links its exact currently authorized visit even though its legacy source fields are null',async()=>{const c=await actualServiceTicketHandoff(readableServiceVisit),html=await c.render();expect(html).toContain('Open Field Service visit');expect(html).toContain('href="/holdings/acme/field-service/service-order-actual-key"');expect(c.read).toHaveBeenCalledExactlyOnceWith(actor,{kind:'field_service_order',id:c.nativeId});expect(html).not.toContain('/commerce/orders/');expect(html).toContain('Original Service intake');});
it('an unavailable Service destination leaves the original case and owner explanation readable without a guessed visit link',async()=>{const c=await actualServiceTicketHandoff(null),html=await c.render();expect(c.read).toHaveBeenCalledExactlyOnceWith(actor,{kind:'field_service_order',id:c.nativeId});expect(html).toContain('Original Service intake');expect(html).toContain('managed in Field Service');expect(html).not.toContain('Open Field Service visit');});
it.each([{orderId:null},{managed:false}])('the original missing/other-source case never asks for a guessed Service destination %#',async options=>{const c=await actualServiceTicketHandoff(readableServiceVisit,options),html=await c.render();expect(c.read).not.toHaveBeenCalled();expect(html).toContain('Original Service intake');expect(html).not.toContain('Open Field Service visit');});
it('unexpected owner destination failures propagate instead of silently claiming that the visit is unavailable',async()=>{const failure=new Error('Original owner database unavailable'),c=await actualServiceTicketHandoff(null,{fail:failure});await expect(c.render()).rejects.toBe(failure);expect(c.read).toHaveBeenCalledExactlyOnceWith(actor,{kind:'field_service_order',id:c.nativeId});});


it('the Support landing presenter reads only the native workspace and preserves filters, source choice and fail-closed configuration', async () => {
    const workspace = {
        items: [
            { id: 'ticket-open', title: 'Pump pressure low', status: 'open', due_date: '2026-11-06', source_kind: 'asset' },
            { id: 'ticket-closed', title: 'Old printer jam', status: 'closed', due_date: null, source_kind: 'general' },
        ],
        sources: [{ id: 'order-1', number: 'SO-1', version: 2, customer_name: 'Acme Customer' }],
        canCreate: true,
        canCreateOrder: true,
        ownReportsOnly: false,
    };
    const requestHeaders = new Headers({host: 'acme.jesadakorn.com'}),
        read = vi.fn(async (incoming: Headers) => {
            expect(incoming).toBe(requestHeaders);
            return workspace;
        }),
        recipients = vi.fn(async (incoming: Headers) => {
            expect(incoming).toBe(requestHeaders);
            return [{ id: 'agent', name: 'Support Agent' }];
        }),
        typed = { kind: 'asset' as const, id: 'asset-1', version: 3, label: 'Asset · Boiler', href: '/assets/asset-1' },
        source = vi.fn(async () => typed),
        rendered: Record<string, unknown>[] = [],
        route = await supportRoute("platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/support/screen.tsx", {
            React,
            requireWorkContext: async () => actor,
            publicScope: (value: WorkContext) => value,
            workspaceBase: () => '/holdings/acme',
            pageError: (error: unknown) => { throw error; },
            createNativeSupportReader: () => ({ workspace: read, recipients }),
            readSourceRecord: source,
            SupportWorkspaceView: (props: Record<string, unknown>) => { rendered.push(props); return React.createElement('div', {}, 'native support workspace'); },
            ApiError: class TestApiError extends Error { readonly status: number; readonly code: string; constructor(status: number, code: string, message: string) { super(message); this.status = status; this.code = code; } },
            currentSession: async () => ({ requestHeaders }),
            PageContent: (props: { children?: React.ReactNode }) => React.createElement('main', {}, props.children),
        }),
        Page = route.default as (props: { params: Promise<{ holdingSlug: string }>; searchParams: Promise<Record<string, string>> }) => Promise<React.ReactNode>;
    vi.stubEnv('ERPX_NATIVE_SUPPORT_READ_CONFIG', 'native-support-read');
    const html = renderToStaticMarkup(await Page({
        params: Promise.resolve({ holdingSlug: 'acme' }),
        searchParams: Promise.resolve({ new: '1', orderId: 'order-1', sourceKind: 'asset', sourceId: 'asset-1', sourceVersion: '3', status: 'open', q: 'pump' }),
    }));
    expect(html).toContain('native support workspace');
    expect(read).toHaveBeenCalledExactlyOnceWith(expect.anything(), 'acme');
    expect(recipients).toHaveBeenCalledExactlyOnceWith(expect.anything(), 'acme', 'order-1');
    expect(source).toHaveBeenCalledExactlyOnceWith(actor, { kind: 'asset', id: 'asset-1', version: 3 });
    expect(rendered[0]).toMatchObject({
        base: '/holdings/acme',
        data: workspace,
        query: { new: '1', orderId: 'order-1', sourceKind: 'asset', sourceId: 'asset-1', sourceVersion: '3', status: 'open', q: 'pump' },
        recipients: [{ id: 'agent', name: 'Support Agent' }],
        source: { id: 'order-1', version: 2 },
        typedSource: { kind: 'asset', id: 'asset-1', version: 3, label: 'Asset · Boiler' },
    });
    const sourceText = await (await import('node:fs/promises')).readFile(new URL('../../../platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/support/screen.tsx', import.meta.url), 'utf8');
    expect(sourceText).toContain('@erpx/support-ui/lib/native-support-read');
    expect(sourceText).not.toContain('@erpx/sales-server');
    expect(sourceText).not.toContain('supportWorkspace');
    vi.unstubAllEnvs();
    const missing = route.default as typeof Page;
    await expect(missing({ params: Promise.resolve({ holdingSlug: 'acme' }), searchParams: Promise.resolve({}) })).rejects.toMatchObject({ status: 503, code: 'NATIVE_SUPPORT_READ_UNAVAILABLE' });
});

it('the native Support workspace preserves filtered rows, source choice, typed evidence and bounded pagination', async () => {
    const rows = Array.from({ length: 31 }, (_, index) => ({
        id: `ticket-${index + 1}`,
        title: index === 0 ? 'Pump pressure low' : index === 30 ? 'Old printer jam' : `Service case ${index + 1}`,
        status: 'open',
        due_date: index === 30 ? null : '2026-11-06',
        source_kind: 'general',
    }));
    const data = { items: rows, sources: [{ id: 'order-1', number: 'SO-1', version: 2, customer_name: 'Acme Customer' }], canCreate: true, canCreateOrder: true, ownReportsOnly: false },
        components = await supportRoute('modules/support/ui/src/components/support-workspace.tsx', {
            React,
            canonicalUiHref: (href: string) => `canonical:${href}`,
            Link: 'a',
            SupportConsole: (props: { data: { canCreate: boolean }; typedSource?: { label: string } }) => React.createElement('div', { 'data-support-console': String(props.data.canCreate) }, props.typedSource?.label ?? ''),
            ActionLink: (props: { href: string; children?: React.ReactNode }) => React.createElement('a', { href: props.href }, props.children),
            Button: (props: { type?: string; children?: React.ReactNode }) => React.createElement('button', { type: props.type }, props.children),
            Field: (props: { children?: React.ReactNode }) => React.createElement('label', {}, props.children),
            Select: (props: { name: string; defaultValue?: string; children?: React.ReactNode }) => React.createElement('select', { name: props.name, defaultValue: props.defaultValue }, props.children),
            Table: 'table',
            TableFrame: (props: { children?: React.ReactNode }) => React.createElement('div', {}, props.children),
            TextInput: (props: { name: string; defaultValue?: string }) => React.createElement('input', { name: props.name, defaultValue: props.defaultValue }),
            FormDisclosure: (props: { open?: boolean; children?: React.ReactNode }) => React.createElement('details', { open: props.open }, props.children),
            StatusBadge: (props: { status: string }) => React.createElement('span', {}, props.status),
        }),
        View = components.SupportWorkspaceView as (props: Record<string, unknown>) => React.ReactNode;
    expect(renderToStaticMarkup(React.createElement(View, {
        base: '/holdings/acme',
        data,
        query: { status: 'open', q: 'pump', page: '1', new: '1', orderId: 'order-1', sourceKind: 'asset', sourceId: 'asset-1', sourceVersion: '3' },
        recipients: [{ id: 'agent', name: 'Support Agent' }],
        source: { id: 'order-1', version: 2 },
        typedSource: { kind: 'asset', id: 'asset-1', version: 3, label: 'Asset · Boiler' },
    }))).toContain('Pump pressure low');
    const filtered = renderToStaticMarkup(React.createElement(View, {
        base: '/holdings/acme',
        data,
        query: { status: 'open', q: 'pump', page: '1' },
        recipients: [],
    }));
    expect(filtered).toContain('Pump pressure low');
    expect(filtered).not.toContain('Service case 2');
    expect(filtered).not.toContain('Old printer jam');
    expect(filtered).toContain('canonical:/holdings/acme/support?new=1');
    expect(filtered).toContain('1 case');
    const paged = renderToStaticMarkup(React.createElement(View, { base: '/holdings/acme', data, query: { status: 'open', page: '1' }, recipients: [] }));
    expect(paged).toContain('Service case 30');
    expect(paged).not.toContain('Old printer jam');
    expect(paged).toContain('canonical:/holdings/acme/support?page=2');
    const created = renderToStaticMarkup(React.createElement(View, {
        base: '/holdings/acme',
        data,
        query: { new: '1', orderId: 'order-1', sourceKind: 'asset', sourceId: 'asset-1', sourceVersion: '3' },
        recipients: [{ id: 'agent', name: 'Support Agent' }],
        source: { id: 'order-1', version: 2 },
        typedSource: { kind: 'asset', id: 'asset-1', version: 3, label: 'Asset · Boiler' },
    }));
    expect(created).toContain('Choose source');
    expect(created).toContain('data-support-console="false"');
    expect(created).toContain('Asset · Boiler');
    expect(created).toContain('canonical:/holdings/acme/support/sla');
    expect(created).toContain('canonical:/holdings/acme/support/incidents');
});

it('the Support case routes delegate to the native Support presenter instead of the Sales customer hub', async () => {
    const { readFile } = await import('node:fs/promises');
    for (const path of [
        'modules/support/ui/src/routes/holdings/[holdingSlug]/customers-sales/customers/service/cases/page.tsx',
        'modules/support/ui/src/routes/holdings/[holdingSlug]/customers-sales/customers/service/cases/[id]/page.tsx',
        'modules/support/ui/src/routes/holdings/[holdingSlug]/customers-sales/customers/service/cases/[id]/[recordSection]/page.tsx',
    ]) {
        const source = await readFile(new URL(`../../../${path}`, import.meta.url), 'utf8');
        expect(source).toContain('_presenters/support/screen');
        expect(source).not.toContain('_presenters/customers/screen');
        expect(source).not.toContain('customers/service/cases/_screen');
    }
    const Screen = vi.fn(async () => React.createElement('div', {}, 'native workspace'));
    const route = await supportRoute("modules/support/ui/src/routes/holdings/[holdingSlug]/customers-sales/customers/service/cases/page.tsx", {
        Screen,
        notFound: () => { throw new Error('not found'); },
        recordSections: {},
        defaultRecordSection: () => 'overview',
    });
    const html = renderToStaticMarkup(await (route.default as (props: { params: Promise<{ holdingSlug: string }>; searchParams: Promise<Record<string, string>> }) => Promise<React.ReactNode>)({
        params: Promise.resolve({ holdingSlug: 'acme' }),
        searchParams: Promise.resolve({ status: 'open' }),
    }));
    expect(html).toContain('native workspace');
    expect(Screen).toHaveBeenCalledOnce();
    await expect((Screen.mock.calls[0] as unknown as [{ params: Promise<{ holdingSlug: string }>; searchParams: Promise<Record<string, string>> }])[0].searchParams).resolves.toEqual({ status: 'open' });
});

it('keeps one fixed Support ticket-evidence projection for the search and by-id readers', async () => {
    const { readFile } = await import('node:fs/promises');
    const source = await readFile(new URL('../../../platform/runtime/server/src/adapters/executive/evidence.ts', import.meta.url), 'utf8');
    expect(source).not.toContain('evidenceSelect');
    expect(source).not.toContain('ticketEvidenceColumns');
    expect(source).toContain('support_rd_exec_incident_evidence_search');
    expect(source).toContain('support_rd_exec_ticket_evidence_search_open');
    expect(source).toContain('support_rd_exec_ticket_evidence_search_overdue');
    expect(source).toContain('support_rd_exec_ticket_evidence_read_open');
    expect(source).toContain('support_rd_exec_ticket_evidence_read_overdue');
});

it('routes both SLA policy point/work reads through the mounted native transport', async () => {
    const { readFile } = await import('node:fs/promises');
    const source = await readFile(new URL('../../../modules/support/server/src/adapters/support-sla.ts', import.meta.url), 'utf8');
    expect(source).not.toContain('policyEligibilitySelect');
    expect(source).not.toContain('SELECT p.*,');
    expect(source).not.toContain('nativeSupportReadAll');
    expect(source).not.toContain('SUPPORT_RD_SLA_POLICY_POINT');
    expect(source).not.toContain('SUPPORT_RD_SLA_POLICY_WORK');
    expect(source).toContain('ERPX_NATIVE_SUPPORT_READ_CONFIG');
    expect(source.match(/support\/sla\/policies/g)).toHaveLength(1);
    expect(source).toContain("'/work'");
    expect(source).toContain('/${encodeURIComponent(id)}');
});

it('plans the three active-organization-node scope probes in Rust with kind-scoped authority', async () => {
    const { readFile } = await import('node:fs/promises');
    const source = await readFile(new URL('../../../modules/support/server/src/adapters/service-access.ts', import.meta.url), 'utf8');
    expect(source).not.toContain('activeOrgNodeSql');
    expect(source).not.toContain('departmentBranchMatch');
    expect(source).not.toContain('organizationProjectionSources');
    for (const kind of [
      'support_rd_service_scope_company',
      'support_rd_service_scope_branch',
      'support_rd_service_scope_department',
    ]) expect(source).toContain(kind);

    const { validateServiceScope } = await import('@erpx/support-server/adapters/service-access');
    const config = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3997',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company' }],
    });
    process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG = config;
    const batch = vi.fn(async () => [{ results: [{ '1': 1 }], success: true, meta: { changes: 0, duration: 0 } }]);
    const db = {
      prepare: (sql: string) => ({ bind: (...values: unknown[]) => ({ sql, values, first: async () => true }) }),
      batch,
    } as unknown as import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase;
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () =>
      new Response(JSON.stringify({ data: { statements: [{ sql: 'SELECT 1', values: [] }] } }), { status: 200, headers: { 'content-type': 'application/json' } }),
    );
    try {
      await validateServiceScope(db, actor, scope);
      const bodies = fetchMock.mock.calls.map(call => JSON.parse(String(call[1]!.body)));
      expect(bodies.map(body => ({ kind: body.kind, values: body.values }))).toEqual([
        { kind: 'support_rd_service_member', values: ['company', 'owner', 'branch', 'department'] },
        { kind: 'support_rd_service_scope_company', values: ['company', 'company'] },
        { kind: 'support_rd_service_scope_branch', values: ['branch', 'company'] },
        { kind: 'support_rd_service_scope_department', values: ['department', 'company', 'branch'] },
      ]);
    } finally {
      fetchMock.mockRestore();
      delete process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG;
    }
});

it('retires the dynamic fragment tail-shape contract; only fixed-arity kinds remain', async () => {
    const bridge = await import('@erpx/support-server/adapters/native-support-read');
    expect(Object.keys(bridge)).not.toContain('nativeSupportReadFragment');
    const { readFile } = await import('node:fs/promises');
    const source = await readFile(new URL('../../../modules/support/server/src/adapters/native-support-read.ts', import.meta.url), 'utf8');
    expect(source).not.toContain('FRAGMENT_KINDS');
    expect(source).not.toContain('tailBindCounts');
    expect(source).not.toContain('support_rd_ticket_portal_valid_bindings');
    expect(source).not.toContain('support_rd_ticket_portal_customer_purchase');
});

it('carries bind order only for the Support ticket and incident read predicates; the native registry owns the SQL', async () => {
    const { readFile } = await import('node:fs/promises');
    const [ticketSource, incidentSource] = await Promise.all([
        readFile(new URL('../../../modules/support/server/src/adapters/support-ticket-read.ts', import.meta.url), 'utf8'),
        readFile(new URL('../../../modules/support/server/src/adapters/support-incident-read.ts', import.meta.url), 'utf8'),
    ]);
    expect(ticketSource).not.toContain('supportAssignmentAccessSql');
    expect(incidentSource).not.toContain('supportAssignmentAccessSql');
    expect(ticketSource).not.toContain('SELECT ');
    expect(incidentSource).not.toContain('SELECT ');

    const { supportTicketReadPredicate } = await import('@erpx/support-server/public/support-ticket-read');
    const { supportIncidentReadPredicate } = await import('@erpx/support-server/public/support-incident-read');
    const readActor = { ...actor, assignmentId: 'assignment' } as WorkContext;
    const ticket = supportTicketReadPredicate(readActor);
    const incident = supportIncidentReadPredicate(readActor);
    expect(ticket.bindings).toEqual(['assignment', 'owner', 'holding_owner']);
    expect(incident.bindings).toEqual(ticket.bindings);
    expect('sql' in ticket).toBe(false);
    expect('sql' in incident).toBe(false);
});

// Retired Next API surface: the route files and app re-exports must not
// resolve; the exact public paths must be carried by native ApiPath entries;
// the native Axum owners and their SQL adapters keep every retired branch.
describe('retired Support Next API routes', () => {
    const retirementRoot = resolve(__dirname, '../../..');
    const readSource = (path: string) => readFileSync(resolve(retirementRoot, path), 'utf8');
    const flatSource = (path: string) => readSource(path).replace(/\s+/g, ' ');
    const retiredSegments = [
        'support',
        'support/sessions',
        'support/sla',
        'support/incidents',
        'support/ticket-portal/[[...path]]',
        'service-teams/[[...path]]',
        'service-teams/preview',
    ] as const;
    const packageRoutes = 'modules/support/ui/src/routes/api/v1/holdings/[holdingSlug]';
    const appRoutes = (app: string) => `apps/${app}/src/app/api/v1/holdings/[holdingSlug]`;
    const retiredFiles = [
        ...retiredSegments.map(segment => `${packageRoutes}/${segment}/route.ts`),
        ...(['support', 'compat'] as const).flatMap(app =>
            retiredSegments.map(segment => `${appRoutes(app)}/${segment}/route.ts`)),
    ] as const;
    const host = 'acme.jesadakorn.com';
    const gatewayEntries = [
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/support`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/evidence`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/support/evidence`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/sessions`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/support/sessions`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/incidents`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/support/incidents`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/sla`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/support/sla`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/sla/policies/work`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/sla/policies/{id}`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/tickets/{id}/events`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/incidents/{id}/events`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/ticket-portal`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/support/ticket-portal`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/support/ticket-portal/{bindingId}`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/support/ticket-portal/{bindingId}/decisions`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/support/ticket-portal/{bindingId}/responses`,
        `${host}|GET|/api/v1/holdings/{holdingSlug}/service-teams`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/service-teams`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/service-teams/preview`,
        `${host}|POST|/api/v1/holdings/{holdingSlug}/service-teams/{id}`,
    ] as const;
    const environment = {
        NODE_ENV: 'test' as const,
        ERPX_DEV_NATIVE_PATHS: gatewayEntries.join(','),
    };

    it('no longer resolves any retired handler or app re-export', () => {
        expect(retiredFiles).toHaveLength(21);
        for (const file of retiredFiles) expect(existsSync(resolve(retirementRoot, file)), file).toBe(false);
    });

    it('publishes exact native gateway entries accepted by nativeApiPath', () => {
        for (const entry of gatewayEntries) expect(entry.split('|')).toHaveLength(3);
        const cases = [
            ['/api/v1/holdings/acme/support?id=ticket-1', 'GET'],
            ['/api/v1/holdings/acme/support?orderId=order-1', 'GET'],
            ['/api/v1/holdings/acme/support', 'POST'],
            ['/api/v1/holdings/acme/support/evidence?id=ticket-1', 'GET'],
            ['/api/v1/holdings/acme/support/evidence', 'POST'],
            ['/api/v1/holdings/acme/support/sessions?id=session-1', 'GET'],
            ['/api/v1/holdings/acme/support/sessions', 'POST'],
            ['/api/v1/holdings/acme/support/incidents?id=incident-1', 'GET'],
            ['/api/v1/holdings/acme/support/incidents', 'POST'],
            ['/api/v1/holdings/acme/support/sla', 'GET'],
            ['/api/v1/holdings/acme/support/sla', 'POST'],
            ['/api/v1/holdings/acme/support/sla/policies/work', 'GET'],
            ['/api/v1/holdings/acme/support/sla/policies/policy-1', 'GET'],
            ['/api/v1/holdings/acme/support/tickets/ticket-1/events', 'GET'],
            ['/api/v1/holdings/acme/support/incidents/incident-1/events', 'GET'],
            ['/api/v1/holdings/acme/support/ticket-portal?ticketId=ticket-1', 'GET'],
            ['/api/v1/holdings/acme/support/ticket-portal', 'POST'],
            ['/api/v1/holdings/acme/support/ticket-portal/binding-1', 'GET'],
            ['/api/v1/holdings/acme/support/ticket-portal/binding-1/decisions', 'POST'],
            ['/api/v1/holdings/acme/support/ticket-portal/binding-1/responses', 'POST'],
            ['/api/v1/holdings/acme/service-teams', 'GET'],
            ['/api/v1/holdings/acme/service-teams', 'POST'],
            ['/api/v1/holdings/acme/service-teams/preview', 'POST'],
            ['/api/v1/holdings/acme/service-teams/team-1', 'POST'],
        ] as const;
        expect(cases.length).toBeGreaterThanOrEqual(gatewayEntries.length);
        for (const [url, method] of cases)
            expect(nativeApiPath(environment, url, host, method), `${method} ${url}`).toBe(true);

        expect(nativeApiPath(environment, '/api/v1/holdings/acme/support', 'other.jesadakorn.com', 'GET')).toBe(false);
        expect(nativeApiPath(environment, '/api/v1/holdings/acme/support', host, 'DELETE')).toBe(false);
        expect(nativeApiPath(environment, '/api/v1/holdings/acme/support/extra', host, 'GET')).toBe(false);
        expect(nativeApiPath(environment, '/api/v1/holdings/acme/service-teams/team-1/preview', host, 'POST')).toBe(false);
        expect(nativeApiPath(environment, '/api/v1/holdings/acme/support/evidence', host, 'DELETE')).toBe(false);
    });

    it('publishes the checked-in Support templates without the broad support prefix', () => {
        const checkedIn = loadNativeApiPaths(resolve(retirementRoot, 'scripts/local/native-api-paths.json'));
        expect(checkedIn.holdingPrefixes ?? []).not.toContain('support');
        expect((checkedIn.holdingPrefixes ?? []).some(prefix => prefix === 'support' || prefix.startsWith('support/'))).toBe(false);
        const checkedEnvironment = {
            NODE_ENV: 'test' as const,
            ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(checkedIn, [{ hostname: host, holdingSlug: 'acme' }]).paths,
        };
        for (const [url, method] of [
            ['/api/v1/holdings/acme/support?id=ticket-1', 'GET'],
            ['/api/v1/holdings/acme/support', 'POST'],
            ['/api/v1/holdings/acme/support/evidence?id=ticket-1', 'GET'],
            ['/api/v1/holdings/acme/support/evidence', 'POST'],
            ['/api/v1/holdings/acme/support/sessions?id=session-1', 'GET'],
            ['/api/v1/holdings/acme/support/sessions', 'POST'],
            ['/api/v1/holdings/acme/support/incidents?id=incident-1', 'GET'],
            ['/api/v1/holdings/acme/support/incidents', 'POST'],
            ['/api/v1/holdings/acme/support/sla', 'GET'],
            ['/api/v1/holdings/acme/support/sla', 'POST'],
            ['/api/v1/holdings/acme/support/sla/policies/work', 'GET'],
            ['/api/v1/holdings/acme/support/sla/policies/policy-1', 'GET'],
            ['/api/v1/holdings/acme/support/tickets/ticket-1/events', 'GET'],
            ['/api/v1/holdings/acme/support/incidents/incident-1/events', 'GET'],
            ['/api/v1/holdings/acme/support/ticket-portal?ticketId=ticket-1', 'GET'],
            ['/api/v1/holdings/acme/support/ticket-portal', 'POST'],
            ['/api/v1/holdings/acme/support/ticket-portal/binding-1', 'GET'],
            ['/api/v1/holdings/acme/support/ticket-portal/binding-1/decisions', 'POST'],
            ['/api/v1/holdings/acme/support/ticket-portal/binding-1/responses', 'POST'],
        ] as const)
            expect(nativeApiPath(checkedEnvironment, url, host, method), `${method} ${url}`).toBe(true);
        for (const [url, method] of [
            ['/api/v1/holdings/acme/support', 'DELETE'],
            ['/api/v1/holdings/acme/support/extra', 'GET'],
            ['/api/v1/holdings/acme/support/native-command', 'POST'],
            ['/api/v1/holdings/acme/support/command-plan', 'POST'],
            ['/api/v1/holdings/acme/support/lock-plan', 'POST'],
            ['/api/v1/holdings/acme/support/auxiliary/workspace', 'GET'],
            ['/api/v1/holdings/acme/support/ticket-portal/binding-1/decisions', 'GET'],
            ['/api/v1/holdings/acme/support/ticket-portal/binding-1/extra', 'POST'],
        ] as const)
            expect(nativeApiPath(checkedEnvironment, url, host, method), `${method} ${url}`).toBe(false);
        expect(nativeApiPath(checkedEnvironment, '/api/v1/holdings/acme/support', 'other.jesadakorn.com', 'GET')).toBe(false);
        expect(nativeApiPath(checkedEnvironment, '/api/v1/holdings/acme/service-teams', host, 'GET')).toBe(true);
    });

    it('keeps the native Axum routes and SQL-owning adapters for every retired branch', () => {
        for (const [file, route, method] of [
            ['platform/composition/src/support_read_http.rs', '/api/v1/holdings/{holding_slug}/support', 'get(read_ticket::<C>)'],
            ['platform/composition/src/support_read_http.rs', '/api/v1/holdings/{holding_slug}/support/incidents', 'get(read_incidents::<C>)'],
            ['platform/composition/src/support_read_http.rs', '/api/v1/holdings/{holding_slug}/support/sla', 'get(read_sla::<C>)'],
            ['platform/composition/src/support_read_http.rs', '/api/v1/holdings/{holding_slug}/support/sessions', 'get(read_sessions::<C>)'],
            ['platform/composition/src/support_session_http.rs', '/api/v1/holdings/{holding_slug}/support/sessions', 'post(post_session::<C>)'],
            ['platform/composition/src/support_ticket_http.rs', '/api/v1/holdings/{holding_slug}/support', 'post(post_ticket::<C>)'],
            ['platform/composition/src/support_sla_http.rs', '/api/v1/holdings/{holding_slug}/support/sla', 'post(post_sla::<C>)'],
            ['platform/composition/src/support_incident_http.rs', '/api/v1/holdings/{holding_slug}/support/incidents', 'post(post_incident::<C>)'],
            ['platform/composition/src/support_evidence_http.rs', '/api/v1/holdings/{holding_slug}/support/evidence', 'post(post_evidence::<C>)'],
            ['modules/support/server/src/adapters/ticket_portal_http.rs', '/api/v1/holdings/{holding_slug}/support/ticket-portal', 'get(staff_workspace).post(prepare)'],
            ['modules/support/server/src/adapters/ticket_portal_http.rs', '/api/v1/holdings/{holding_slug}/support/ticket-portal/{binding_id}', 'get(staff_binding_workspace)'],
            ['modules/support/server/src/adapters/ticket_portal_http.rs', '/api/v1/holdings/{holding_slug}/support/ticket-portal/{binding_id}/decisions', 'post(decide)'],
            ['modules/support/server/src/adapters/ticket_portal_http.rs', '/api/v1/holdings/{holding_slug}/support/ticket-portal/{binding_id}/responses', 'post(respond)'],
            ['modules/support/server/src/adapters/service_teams_http.rs', '/api/v1/holdings/{holding_slug}/service-teams', 'get(options).post(save_create)'],
            ['modules/support/server/src/adapters/service_teams_http.rs', '/api/v1/holdings/{holding_slug}/service-teams/preview', 'post(preview_create)'],
            ['modules/support/server/src/adapters/service_teams_http.rs', '/api/v1/holdings/{holding_slug}/service-teams/{id}', 'post(save_update)'],
        ] as const)
            expect(flatSource(file), `${file} ${method} ${route}`).toContain(`"${route}", ${method}`);

        for (const file of [
            'modules/support/server/src/adapters/support_ticket_read.rs',
            'modules/support/server/src/adapters/support_auxiliary.rs',
            'modules/support/server/src/adapters/service_teams_pg.rs',
            'modules/support/server/src/adapters/ticket_portal_pg.rs',
        ] as const) expect(readSource(file), file).toMatch(/sqlx::query|query_as|query_scalar|PgPool/);
    });

    it('preserves the native {data} envelope without a Next presenter route', () => {
        expect(readSource('modules/support/server/src/adapters/support_http.rs')).toContain('json!({"data": value})');
        for (const file of [
            'modules/support/ui/src/components/support-console.tsx',
            'modules/support/ui/src/components/support-session-console.tsx',
            'modules/support/ui/src/components/support-incident-console.tsx',
        ] as const) expect(readSource(file), file).toContain('result.data.id');

        const evidence = readSource('modules/support/ui/src/components/support-evidence-console.tsx');
        expect(evidence).toContain('`/api/v1${base}/support/evidence`');
        expect(evidence).not.toContain('`/api/v1${base}/support`');
    });
});
