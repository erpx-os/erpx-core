import {describe,expect,test,vi} from 'vitest';
import {createServer, type IncomingMessage} from "node:http";
import {existsSync,readFileSync} from 'node:fs';
import {createPayrollDeductionApplication,type PayrollDeductionItem} from "@erpx/people-payroll-server/application/payroll-deductions";
import {createSpendingTemplateApplication,type SpendingTemplatePorts} from "@erpx/people-payroll-server/application/spending-templates";
import {createPeopleWorkspaceApplication,type PeopleWorkspacePorts} from "@erpx/people-payroll-server/application/people-workspace";
import {createPeopleMoveApplication,type PeopleMovePorts} from "@erpx/people-payroll-server/application/people-move";
import {createPeopleHrApplication,type PeopleHrPorts,type PeopleHrRepository} from "@erpx/people-payroll-server/application/people-hr-settings";
import type {SpendingTemplateInput} from "@erpx/people-payroll-server/domain/spending-templates";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {nativeHoldingDirectory} from "../../../modules/people-payroll/server/src/adapters/native-holding-directory-read";

const actor:WorkContext={userId:'owner',name:'Owner',email:'owner@example.test',assignmentId:'assignment',role:'holding_owner',companyId:'company',branchId:null,departmentId:null,holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',scope:{kind:'holding',holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',companyId:'company'},assignmentScope:'holding',inherited:false,modules:['people_payroll'],assignments:[],workspaces:[],authority:{sessionId:'session',revision:1,assignmentVersion:1}};
/** Unknown operations fail immediately, so fixtures cannot hide an unexpected side effect. */
function strictPorts<Ports extends object>(facts:Partial<Ports>):Ports{return new Proxy(facts,{get(target,name){if(name in target)return target[name as keyof Ports];return ()=>{throw new Error('Unexpected port: '+String(name));};}}) as Ports;}

describe("native Holding directory SSR", () => {
  const person = {
    id: "engagement-b", personId: "person-b", userId: null, engagementId: "engagement-b", companyId: "other-company",
    branchId: null, departmentId: null, positionId: null, legalName: "Colleague", jobTitle: "Engineer",
    workEmail: "person-b@example.test", workPhone: null,
  };
  const directory = {
    companies: [{ id: "other-company", slug: "other", name: "Other Company" }],
    nodes: [], levels: [], positions: [], people: [person],
  };
  const incoming = new Headers({
    host: "holding.example.test", cookie: "__Host-erpx-product=fixture; erpx_company_holding=company",
    "x-erpx-context-company": "forged", "x-erpx-workspace-department": "forged",
  });

  async function withNativeReply(
    handle: (request: IncomingMessage) => { status: number; body: unknown },
    verify: () => Promise<void>,
  ) {
    const server = createServer((request, response) => {
      const { status, body } = handle(request);
      response.writeHead(status, { "Content-Type": "application/json" });
      response.end(JSON.stringify(body));
    });
    const previous = process.env.ERPX_NATIVE_PEOPLE_DIRECTORY_API;
    try {
      await new Promise<void>((resolve, reject) => {
        server.once("error", reject);
        server.listen(0, "127.0.0.1", resolve);
      });
      const address = server.address();
      if (!address || typeof address === "string") throw new Error("Expected a loopback test address");
      process.env.ERPX_NATIVE_PEOPLE_DIRECTORY_API = `http://127.0.0.1:${address.port}`;
      await verify();
    } finally {
      if (previous === undefined) delete process.env.ERPX_NATIVE_PEOPLE_DIRECTORY_API;
      else process.env.ERPX_NATIVE_PEOPLE_DIRECTORY_API = previous;
      if (server.listening) await new Promise<void>((resolve, reject) =>
        server.close(error => error ? reject(error) : resolve()));
    }
  }

  test("forwards the original cookie and server-resolved scope, including a second Company in the response", async () => {
    const scoped: WorkContext = {
      ...actor, branchId: "branch", departmentId: "department",
      scope: {
        ...actor.scope, kind: "department", branchId: "branch", branchSlug: "north",
        departmentId: "department", departmentSlug: "engineering", departmentName: "Engineering",
      },
    };
    const handle = vi.fn((request: IncomingMessage) => {
      const { url, method, headers } = request;
      recorded = { url, method, headers };
      return { status: 200, body: { data: directory } };
    });
    let recorded: Pick<IncomingMessage, "url" | "method" | "headers"> | undefined;
    await withNativeReply(handle, async () =>
      expect(await nativeHoldingDirectory(scoped, incoming)).toEqual(directory));
    expect(handle).toHaveBeenCalledOnce();
    expect(recorded).toMatchObject({
      method: "GET", url: "/api/v1/holdings/holding/people-public-directory",
      headers: {
        host: "holding.example.test", cookie: incoming.get("cookie"),
        "x-erpx-context-company": "company", "x-erpx-context-assignment": "assignment",
        "x-erpx-context-revision": "1", "x-erpx-context-assignment-version": "1",
        "x-erpx-workspace-branch": "north", "x-erpx-workspace-department": "engineering",
      },
    });
  });

  test("rejects unexpected private fields and preserves a native stale-role failure", async () => {
    const replies = vi.fn()
      .mockReturnValueOnce({ status: 200, body: { data: { ...directory, people: [{ ...person, privateEmail: "private@example.test" }] } } })
      .mockReturnValueOnce({ status: 409, body: { error: { code: "WORK_CONTEXT_CHANGED", message: "Reload the workspace." } } });
    await withNativeReply(replies, async () => {
      await expect(nativeHoldingDirectory(actor, incoming)).rejects.toMatchObject({
        status: 503, code: "PEOPLE_PAYROLL_HOLDING_DIRECTORY_UNAVAILABLE",
      });
      await expect(nativeHoldingDirectory(actor, incoming)).rejects.toMatchObject({
        status: 409, code: "WORK_CONTEXT_CHANGED",
      });
    });
  });

  test("reads the complete directory beyond the Leave Calendar response ceiling", async () => {
    const people = Array.from({ length: 10000 }, (_, i) => ({
      ...person, id: `engagement-${i}`, engagementId: `engagement-${i}`, personId: `person-${i}`,
    }));
    const body = { data: { ...directory, people } };
    expect(Buffer.byteLength(JSON.stringify(body))).toBeGreaterThan(2 * 1024 * 1024);
    await withNativeReply(() => ({ status: 200, body }), async () => {
      const result = await nativeHoldingDirectory(actor, incoming);
      expect(result.people).toHaveLength(people.length);
      expect(result.people.at(-1)).toEqual(people.at(-1));
    });
  });

  test("does not permit a move for an item in a different Company in the native directory", async () => {
    const authorize = vi.fn();
    const arrangement = vi.fn();
    const app = createPeopleMoveApplication(strictPorts<PeopleMovePorts>({
      authorize, directory: async () => directory, arrangement,
    }));
    await expect(app.loadPeopleMove(actor, "person", person.id)).rejects.toMatchObject({ code: "MOVE_SOURCE_NOT_FOUND" });
    expect(authorize).toHaveBeenNthCalledWith(1, actor, "people.manage");
    expect(authorize).toHaveBeenNthCalledWith(2, actor, "organization.manage");
    expect(arrangement).not.toHaveBeenCalled();
  });
});
describe('Payroll cancellation authority (retired TypeScript application)',()=>{
 test('the TS application is absent and the Rust payroll-run domain owns cancellation',()=>{
  expect(existsSync(new URL('../../../modules/people-payroll/server/src/application/payroll-cancellation.ts',import.meta.url))).toBe(false);
  const rs=readFileSync(new URL('../../../modules/people-payroll/server/src/domain/payroll_run.rs',import.meta.url),'utf8');
  expect(rs).toContain('pub const CANCEL_OPERATION');
  expect(rs).toContain('pub fn cancellable');
 });
});
const spendingInput:SpendingTemplateInput={expectedVersion:1,reason:'Reviewed approval routing',exceptions:[{positionId:'position',requestKind:null,action:'skip_supervisor',supervisorUserId:null,reason:'Independent accounting approval'}]};
function spending(overrides:Partial<SpendingTemplatePorts>={}){const commits:unknown[]=[],ports:SpendingTemplatePorts={clock:{now:()=>42},authorize:a=>a,read:async()=>null,activePosition:async()=>true,commit:async(mutation,result)=>{commits.push(mutation);return result;},...overrides};return {commits,app:createSpendingTemplateApplication(ports)};}
describe('Spending routing exceptions',()=>{
 test('company-wide exception editing requires a holding assignment',async()=>{const f=spending();await expect(f.app.saveSpendingTemplate({...actor,assignmentScope:'branch'},spendingInput,'key')).rejects.toMatchObject({code:'COMPANY_AUTHORITY_REQUIRED'});expect(f.commits).toEqual([]);});
 test('duplicate and empty selectors cannot broaden routing silently',async()=>{for(const exceptions of [[spendingInput.exceptions[0],spendingInput.exceptions[0]],[{...spendingInput.exceptions[0],positionId:null}]]){const f=spending();await expect(f.app.saveSpendingTemplate(actor,{...spendingInput,exceptions},'key')).rejects.toMatchObject({code:'EXCEPTION_SELECTOR_REQUIRED'});expect(f.commits).toEqual([]);}});
 test('an unavailable position or unnamed independent supervisor fails before commit',async()=>{await expect(spending({activePosition:async()=>false}).app.saveSpendingTemplate(actor,spendingInput,'key')).rejects.toMatchObject({code:'POSITION_INVALID'});await expect(spending().app.saveSpendingTemplate(actor,{...spendingInput,exceptions:[{...spendingInput.exceptions[0],action:'named_supervisor'}]},'key')).rejects.toMatchObject({code:'SUPERVISOR_REQUIRED'});});
 test('accepted routing preserves expected version and one injected decision time',async()=>{const f=spending();expect(await f.app.saveSpendingTemplate(actor,spendingInput,'key')).toEqual({id:'company',version:2});expect(f.commits).toEqual([{actor,input:spendingInput,key:'key',version:2,now:42}]);});
});
function deduction(repayments:Array<{id:string;version:number;amount_minor:number}>,components:Array<{code:string;kind:string;amountMinor:number}>){const items:PayrollDeductionItem[]=[{id:'item',engagement_id:'engagement',input_snapshot_json:JSON.stringify({advanceRepayments:repayments}),result_json:JSON.stringify({explanation:{components}})}],stage=vi.fn(async()=>({guards:['guard'],steps:['consume']}));return {stage,app:createPayrollDeductionApplication({clock:{now:()=>42},items:async()=>items,stage})};}
const repayment={id:'installment',version:2,amount_minor:100},component={code:'payroll-advance:installment',kind:'deduction',amountMinor:100};
describe('Payroll deductions retain independently approved installment provenance',()=>{
 test('each source must match exactly one positive integer deduction component',async()=>{for(const components of [[],[component,component],[{...component,amountMinor:99}]]){const f=deduction([repayment],components);await expect(f.app.preparePayrollDeductionConsumption(actor,'run','journal','receivable','key')).rejects.toMatchObject({code:'PAYROLL_DEDUCTION_SOURCE_CHANGED'});expect(f.stage).not.toHaveBeenCalled();}});
 test('unmapped sources and duplicate installments never stage an effect',async()=>{for(const [rows,receivable] of [[[repayment],undefined],[[repayment,repayment],'receivable']] as const){const f=deduction([...rows],[component]);await expect(f.app.preparePayrollDeductionConsumption(actor,'run','journal',receivable,'key')).rejects.toMatchObject({code:'PAYROLL_DEDUCTION_SOURCE_CHANGED'});expect(f.stage).not.toHaveBeenCalled();}});
 test('a deduction without its approved source is rejected even when it looks like an advance',async()=>{const f=deduction([],[component]);await expect(f.app.preparePayrollDeductionConsumption(actor,'run','journal','receivable','key')).rejects.toMatchObject({code:'PAYROLL_DEDUCTION_SOURCE_CHANGED'});});
 test('valid deductions stage exact installment versions and one fixed timestamp',async()=>{const f=deduction([repayment],[component]);expect(await f.app.preparePayrollDeductionConsumption(actor,'run','journal','receivable','key')).toEqual({guards:['guard'],steps:['consume']});expect(f.stage).toHaveBeenCalledWith({actor,runId:'run',journalId:'journal',receivableAccountId:'receivable',key:'key',now:42,installments:[{id:'installment',version:2,amount:100,itemId:'item',engagementId:'engagement'}]});});
 test('ordinary payroll with no advances does not need a recovery receivable',async()=>{const f=deduction([],[]);expect(await f.app.preparePayrollDeductionConsumption(actor,'run','journal',undefined,'key')).toEqual({guards:[],steps:[]});expect(f.stage).not.toHaveBeenCalled();});
});
function hr(repository:Partial<PeopleHrRepository>={}){const prepare=vi.fn(async()=>{}),ports=strictPorts<PeopleHrPorts>({clock:{now:()=>Date.UTC(2026,0,1,20)},prepare,repository:strictPorts<PeopleHrRepository>(repository)});return {prepare,ports,app:createPeopleHrApplication(ports)};}
describe('People working-time and move privacy',()=>{
 test('new-person placement uses existing organization authority without exposing it to other HR readers',async()=>{
  const fixture=<Facts extends object>(facts:Partial<Facts>)=>Object.assign(strictPorts<Facts>(facts),{then:undefined});
  const authority=(permissions:string[]):WorkContext=>({...actor,iam:{permissions,grantablePermissions:[],roleRevision:1,identityVersion:1,principalId:'owner',personId:null,freshUntil:9999999999999}});
  const cases:{selected:WorkContext;mayMaintain:boolean;mayStructure:boolean}[]=[{selected:actor,mayMaintain:true,mayStructure:true},{selected:{...actor,role:'people_manager'},mayMaintain:true,mayStructure:false},{selected:authority(['people.manage']),mayMaintain:true,mayStructure:false},{selected:authority([]),mayMaintain:false,mayStructure:false}];
  for(const {selected,mayMaintain,mayStructure} of cases){
   const prepare=vi.fn(async()=>{}),organizationData=fixture<Awaited<ReturnType<PeopleHrPorts['organization']>>>({positions:[]}),organization=vi.fn(async()=>organizationData);
   const directoryOptions=vi.fn(async()=>[]),staffSettings=vi.fn(async()=>fixture<Awaited<ReturnType<PeopleHrPorts['staffSettings']>>>({})),lifecycle=vi.fn(async()=>fixture<Awaited<ReturnType<PeopleHrPorts['lifecycle']>>>({}));
   const app=createPeopleHrApplication(strictPorts<PeopleHrPorts>({prepare,organization,directoryOptions,staffSettings,lifecycle,repository:strictPorts<PeopleHrRepository>({})}));
   if(!mayMaintain){await expect(app.peopleNewPersonData(selected)).rejects.toMatchObject({code:'HR_SETTINGS_FORBIDDEN'});expect(prepare).not.toHaveBeenCalled();expect(directoryOptions).not.toHaveBeenCalled();expect(organization).not.toHaveBeenCalled();continue;}
   const result=await app.peopleNewPersonData(selected);
   expect(prepare).toHaveBeenCalledExactlyOnceWith(selected);expect(directoryOptions).toHaveBeenCalledExactlyOnceWith(selected);expect(staffSettings).toHaveBeenCalledExactlyOnceWith(selected);expect(lifecycle).toHaveBeenCalledExactlyOnceWith(selected);
   if(mayStructure){expect(result.organization).toBe(organizationData);expect(organization).toHaveBeenCalledExactlyOnceWith(selected);}else{expect(result.organization).toBeNull();expect(organization).not.toHaveBeenCalled();}
  }
 });
 test('HR setting discovery is unavailable to a scoped workspace',async()=>{const f=hr();await expect(f.app.peopleHrSettingsData({...actor,departmentId:'department'})).rejects.toMatchObject({code:'COMPANY_SCOPE_REQUIRED'});expect(f.prepare).not.toHaveBeenCalled();});
 test('working-time details stop when the engagement is outside the selected workspace',async()=>{const f=hr({engagement:async()=>null});await expect(f.app.peopleWorkingTimeData(actor,'foreign')).rejects.toMatchObject({code:'ENGAGEMENT_NOT_FOUND'});});
 test('workweek snapshots decode without a database and use Bangkok at the injected clock',async()=>{const f=hr({engagement:async()=>({id:'engagement',person_id:'person',branch_id:null,department_id:null}),assignments:async()=>({results:[{id:'working-time',policy_version_id:'policy',holiday_calendar_id:null,effective_from:'2025-01-01',effective_to:null,version:1,policy:'Weekdays',workweek_json:'[1,2,3,4,5]',timezone:'Asia/Bangkok',calendar:null}]}),policies:async()=>({results:[]}),calendars:async()=>({results:[]}),eligibility:async()=>null});const result=await f.app.peopleWorkingTimeData(actor,'engagement');expect(result.assignments[0].workweek_json).toEqual([1,2,3,4,5]);expect(result.asOf).toBe('2026-01-02');expect(result.canManage).toBe(true);});
 test('a move cannot omit an inaccessible engagement from its impact report',async()=>{const f=hr({affectedPeople:async()=>({results:[{engagement_id:'one',person_id:'person',name:'Person'}]})});await expect(f.app.peopleMoveWorkImpact(actor,['one','two'])).rejects.toMatchObject({code:'ENGAGEMENT_NOT_FOUND'});});
 test('move impact excludes roster and pay projections unless their permissions are granted',async()=>{const f=hr({affectedPeople:async()=>({results:[{engagement_id:'one',person_id:'person',name:'Person'}]}),futureLeaves:async()=>({results:[]}),currentPolicies:async()=>({results:[]})});const scoped={...actor,iam:{permissions:['people.manage'],grantablePermissions:[],roleRevision:1,identityVersion:1,principalId:'owner',personId:null,freshUntil:9999999999999}};const result=await f.app.peopleMoveWorkImpact(scoped,['one','one']);expect(result.people).toEqual([{engagementId:'one',name:'Person',upcomingShifts:null,upcomingLeave:0,policy:null,calendar:null}]);});
});
describe('People workspace public graph and private arrangements',()=>{
 test('a public reader never loads archived or administrative arrangement details',async()=>{const prepare=vi.fn(async()=>{}),ports=strictPorts<PeopleWorkspacePorts>({directory:async()=>({companies:[],nodes:[],levels:[],positions:[],people:[]}),prepare});const result=await createPeopleWorkspaceApplication(ports).peopleWorkspaceData({...actor,iam:{permissions:[],grantablePermissions:[],roleRevision:1,identityVersion:1,principalId:'owner',personId:null,freshUntil:9999999999999}},{status:'archived'});expect(result.canManageStructure).toBe(false);expect(result.archivedPeople).toEqual([]);expect(result.accessOrganization).toBeNull();expect(prepare).toHaveBeenCalledOnce();});
});

import {createPeopleTemplateApplication,type PeopleTemplatePorts,type PeopleTemplateRepository} from "@erpx/people-payroll-server/application/people-templates";
import type {TemplateDefinition,TemplateRow,AttributeRow} from "@erpx/people-payroll-server/domain/people-templates";
import type {IamActor} from "@erpx/identity-access-server/public/iam-context";
import {createLeaveEvidenceApplication,type LeaveEvidencePorts,type LeaveEvidenceRepository} from "@erpx/people-payroll-server/application/leave-evidence";
import {peopleExplorerTabs as serverTabs} from "@erpx/people-payroll-server/domain/people-explorer-detail";
import {peopleExplorerTabs as uiTabs} from "@erpx/people-payroll-ui/lib/people-explorer";
const iamActor:IamActor={role:'holding_owner',userId:'owner',assignmentId:'assignment',companyId:'company',sessionId:'session',holdingId:'holding',scopeKind:'holding',scopeNodeId:null,branchId:null,departmentId:null,platform:false};
const definition:TemplateDefinition={onboardingTasks:['Confirm identity'],offboardingTasks:['Return equipment'],attributes:[]};
const template=(patch:Partial<TemplateRow>={}):TemplateRow=>({id:'template',name:'Standard',version:1,definition,...patch});
function templates(overrides:Partial<PeopleTemplateRepository>={}){const writes:string[]=[],repository=strictPorts<PeopleTemplateRepository>({templates:async()=>({rows:[template()],rowCount:1}),publishedTemplate:async()=>({rows:[template()],rowCount:1}),adoptionTemplate:async()=>({rows:[template()],rowCount:1}),settings:async()=>({rows:[],rowCount:0}),attributes:async()=>({rows:[],rowCount:0}),updateSettings:async()=>{writes.push('settings');return {rows:[],rowCount:1};},recordAdoption:async()=>{writes.push('adoption');return {rows:[],rowCount:1};},...overrides}),ports:PeopleTemplatePorts={repository,clock:{now:()=>42},identifiers:{next:()=> 'template-id'},hash:value=>value,companyScope:()=>{},authorize:()=>{},command:async(_actor,_key,_operation,_input,_permission,run)=>run(repository),preview:run=>run(repository)};return {writes,ports,app:createPeopleTemplateApplication(ports)};}
const adoption={templateId:'template',revision:1,reason:'Reviewed Company template'};
describe('Holding template reviewed adoption',()=>{
 test('platform and unbound holding requests fail before accessing repository facts',async()=>{for(const candidate of [{...iamActor,platform:true},{...iamActor,holdingId:null}])await expect(templates().app.peopleTemplatesData(candidate)).rejects.toMatchObject({code:'HOLDING_REQUIRED'});});
 test('a published template revision cannot overwrite a different reviewed version',async()=>{await expect(templates().app.saveHoldingTemplate(iamActor,{id:'template',expectedVersion:0,name:'Standard',definition,reason:'Reviewed tasks'},'key')).rejects.toMatchObject({code:'TEMPLATE_CHANGED'});});
 test('adoption requires the exact current template revision',async()=>{await expect(templates().app.adoptHoldingTemplate(iamActor,{...adoption,revision:2},'key',true)).rejects.toMatchObject({code:'TEMPLATE_CHANGED'});});
 test('preview changes no settings, and its token binds retained Company configuration',async()=>{const f=templates(),preview=await f.app.adoptHoldingTemplate(iamActor,adoption,'key',true);expect(f.writes).toEqual([]);expect(preview.onboardingTasks).toEqual(['Confirm identity']);await expect(f.app.adoptHoldingTemplate(iamActor,{...adoption,previewToken:'obsolete'},'key',false)).rejects.toMatchObject({code:'TEMPLATE_PREVIEW_CHANGED'});expect(f.writes).toEqual([]);const result=await f.app.adoptHoldingTemplate(iamActor,{...adoption,previewToken:preview.previewToken},'key',false);expect(result.previewToken).toBe(preview.previewToken);expect(f.writes).toEqual(['settings','adoption']);});
 test('template attributes retain field type, target and prior choices',async()=>{const field:TemplateDefinition['attributes'][number]={key:'staff-category',label:'Category',help:'',target:'person',type:'single-select',required:false,options:['A','B'],archived:false};const old:AttributeRow={id:'template:template:staff-category',version:1,definition:{...field,options:['A','B','C']}};const f=templates({adoptionTemplate:async()=>({rows:[template({definition:{...definition,attributes:[field]}})],rowCount:1}),attributes:async()=>({rows:[old],rowCount:1}),groupReferences:async()=>({rows:[],rowCount:0})});const preview=await f.app.adoptHoldingTemplate(iamActor,adoption,'key',true);await expect(f.app.adoptHoldingTemplate(iamActor,{...adoption,previewToken:preview.previewToken},'key',false)).rejects.toMatchObject({code:'TEMPLATE_FIELD_INCOMPATIBLE'});expect(f.writes).toEqual([]);});
 test('new template field ACLs cannot refer to an absent active Company role',async()=>{const field:TemplateDefinition['attributes'][number]={key:'reviewer',label:'Reviewer',help:'',target:'person',type:'text',required:false,options:[],archived:false,ownerRole:'missing-role'};const f=templates({adoptionTemplate:async()=>({rows:[template({definition:{...definition,attributes:[field]}})],rowCount:1}),activeRole:async()=>({rows:[],rowCount:0})});const preview=await f.app.adoptHoldingTemplate(iamActor,adoption,'key',true);await expect(f.app.adoptHoldingTemplate(iamActor,{...adoption,previewToken:preview.previewToken},'key',false)).rejects.toMatchObject({code:'ATTRIBUTE_ROLE_INVALID'});expect(f.writes).toEqual([]);});
});
function evidence(repository:Partial<LeaveEvidenceRepository>,canonical=true){return createLeaveEvidenceApplication(strictPorts<LeaveEvidencePorts>({repository:strictPorts<LeaveEvidenceRepository>(repository),canonicalAttachments:()=>canonical}));}
describe('Leave restricted evidence and retained source identities',()=>{
 test('a physical attachment reused through multiple links counts once',async()=>{const app=evidence({availableCanonical:async()=>({results:[{id:'set-one',source_id:'source'},{id:'set-two',source_id:'source'}]})});expect(await app.availableLeaveEvidence('request',{purposeKey:'medical_certificate',minimumCount:2})).toEqual({count:1,setIds:['set-one','set-two']});});
 test('a canonical lane cannot silently count historical unlinked sources',async()=>{const app=evidence({availableCanonical:async()=>({results:[]}),availableLegacy:async()=>{throw Error('legacy leak');}});expect(await app.availableLeaveEvidence('request',{purposeKey:'medical_certificate',minimumCount:1})).toEqual({count:0,setIds:[]});});
 test('historical source reuse still cannot satisfy the policy twice',async()=>{const app=evidence({availableCanonical:async()=>({results:[{id:'set',source_id:'source'}]}),availableLegacy:async()=>({results:[{id:'source'},{id:'legacy'}]})},false);expect(await app.availableLeaveEvidence('request',{purposeKey:'medical_certificate',minimumCount:2})).toEqual({count:2,setIds:['set']});});
 test('only an editable requester may write restricted evidence',async()=>{const target={id:'request',company_id:'company',branch_id:null,department_id:null,created_by:'requester',state:'draft',version:1},app=evidence({target:async()=>target});await expect(app.assertLeaveAttachmentAccess(actor,{leaveRequestId:'request',purposeKey:'medical_certificate',operation:'write'})).rejects.toMatchObject({code:'LEAVE_EVIDENCE_REQUESTER_REQUIRED'});expect(await app.assertLeaveAttachmentAccess({...actor,userId:'requester'},{leaveRequestId:'request',purposeKey:'medical_certificate',operation:'write'})).toMatchObject({editable:true,version:1});target.state='approved';await expect(app.assertLeaveAttachmentAccess({...actor,userId:'requester'},{leaveRequestId:'request',purposeKey:'medical_certificate',operation:'write'})).rejects.toMatchObject({code:'LEAVE_EVIDENCE_REQUESTER_REQUIRED'});});
});
test('server section authority preserves every existing UI tab across all object kinds',()=>{for(const kind of ['company','branch','department','team','position','person','level','unassigned'] as const)for(const manage of [true,false])for(const pay of [true,false])expect(serverTabs(kind,manage,pay)).toEqual(uiTabs(kind,manage,pay));});

import {createPeoplePayrollApplication,type PeoplePayrollPorts} from "@erpx/people-payroll-server/application/people-payroll";
import {createPeopleEvaluationApplication,type PeopleEvaluationPorts,type PeopleEvaluationRepository} from "@erpx/people-payroll-server/application/people-evaluation";
import {createEvaluationQuerySchema} from "@erpx/people-payroll-server/domain/people-evaluation";
import {validateEvaluationAiResult,type EvaluationAiFacts} from "@erpx/people-payroll-server/domain/people-evaluation-ai";
import {createPeopleLifecycleApplication,type PeopleLifecyclePorts,type PeopleLifecycleRepository} from "@erpx/people-payroll-server/application/people-lifecycle";
import {packageInput} from "@erpx/people-payroll-ui/lib/people-lifecycle";
import {createLeaveSelfServiceApplication,type LeaveSelfServicePorts} from "@erpx/people-payroll-server/application/leave-self-service";
import {createPeopleRosterApplication,type PeopleRosterPorts} from "@erpx/people-payroll-server/application/people-roster";
import {createDirectoryProjectionApplication,type DirectoryProjectionRepository} from "@erpx/people-payroll-server/application/directory-projection";

function payroll(overrides:Partial<PeoplePayrollPorts<string>>={}){return createPeoplePayrollApplication(strictPorts<PeoplePayrollPorts<string>>({authorize:a=>a,...overrides}));}
describe('Whole Payroll query authority is independent of database preparation',()=>{
 test('scoped payroll pagination fails before any resource or query port',async()=>{for(const scoped of [{...actor,branchId:'branch'},{...actor,departmentId:'department'}]){await expect(payroll().payrollRunsPage(scoped)).rejects.toMatchObject({code:'COMPANY_PAYROLL_SCOPE_REQUIRED'});}});
 test('paging cannot substitute a request company for the authorized company',async()=>{const pagedRuns=vi.fn(async()=>({items:[],nextCursor:null,previousCursor:null,hasMore:false})),prepare=vi.fn(async()=>{});await payroll({pagedRuns,prepare}).payrollRunsPage(actor,'cursor');expect(prepare).toHaveBeenCalledWith('holding');expect(pagedRuns).toHaveBeenCalledWith('company','cursor');});
 test('revoked authorization fails before resource initialization even for a read query',async()=>{const prepare=vi.fn(async()=>{});await expect(payroll({authorize:()=>{throw new BusinessRuleError(403,'PERMISSION_REQUIRED','Revoked');},prepare}).payrollRunsPage(actor)).rejects.toMatchObject({code:'PERMISSION_REQUIRED'});expect(prepare).not.toHaveBeenCalled();});
});
function evaluation(repository:Partial<PeopleEvaluationRepository<string>>={},overrides:Partial<PeopleEvaluationPorts<string>>={}){const batch=vi.fn(async()=>[]),capture=vi.fn(async(a:WorkContext)=>a),ports=strictPorts<PeopleEvaluationPorts<string>>({repository:strictPorts<PeopleEvaluationRepository<string>>({stageEvaluationAuthorityEffect:async id=>'cleanup:'+id,...repository}),clock:{now:()=>42},ids:{newId:()=> 'authority-key'},authorize:a=>a,purchasedHistory:async()=>{},captureAuthority:capture,authorityGuards:()=>['grant-guard'],batch,querySchema:createEvaluationQuerySchema(2026),...overrides});return {batch,capture,app:createPeopleEvaluationApplication(ports)};}
describe('Evaluation revalidates authority and retains scope',()=>{
 test('supporting owners receive the same captured selected actor and employee/source scope rather than a reconstructed role',async()=>{const tasks=vi.fn(async()=>({results:[{id:'task',title:'Authorized source'}]})),projects=vi.fn(async()=>({results:[]})),learning=vi.fn(async()=>({results:[]})),f=evaluation({readEvaluationEvidenceSourcesTasksprojectslearning:tasks,readEvaluationEvidenceSourcesTasksprojectslearning2:projects,readEvaluationEvidenceSourcesTasksprojectslearning3:learning}),employee={id:'engagement',personId:'person',name:'Employee',userId:'employee',positionId:null,levelId:null,jobTitle:'Employee',branchId:'branch',departmentId:'department',department:'Department',currency:'THB',startDate:'2026-01-01',endDate:null,version:1};expect(await f.app.evaluationEvidenceSources(actor,employee,'source')).toEqual([{type:'task',id:'task',title:'Authorized source'}]);for(const source of [tasks,projects,learning])expect(source).toHaveBeenCalledWith(actor.companyId,'employee','source','source',actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor);});
 test('an unavailable Performance capability fails before selected authority or private Evaluation sources',async()=>{const f=evaluation({}, {purchasedHistory:async()=>{throw new BusinessRuleError(403,'PACKAGE_REQUIRED','Actual Performance required');}});await expect(f.app.evaluationAuthority(actor)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});expect(f.capture).not.toHaveBeenCalled();expect(f.batch).not.toHaveBeenCalled();});
 test('authority changes during the batch become an explicit access-change error',async()=>{const f=evaluation({}, {batch:async()=>{throw Error('revoked during guard');}});await expect(f.app.evaluationAuthority(actor)).rejects.toMatchObject({status:403,code:'EVALUATION_ACCESS_CHANGED'});});
 test('permission checks receive the freshly captured actor and atomic authority cleanup',async()=>{const captured={...actor,assignmentId:'new-assignment'},authorize=vi.fn((a:WorkContext)=>a),f=evaluation({}, {captureAuthority:async()=>captured,authorize});expect(await f.app.evaluationAuthority(actor,'people.manage')).toBe(captured);expect(authorize).toHaveBeenCalledWith(captured,'people.manage');expect(f.batch).toHaveBeenCalledWith(['grant-guard','cleanup:authority-key'],{companyId:'company',key:'authority-key'});});
 test('employee resolution never expands the owner-supplied visible team facts',async()=>{const f=evaluation({readEvaluationEmployeesRows:async()=>({results:[]})});await expect(f.app.evaluationEmployee(actor,'foreign-engagement')).rejects.toMatchObject({code:'EVALUATION_EMPLOYEE_NOT_FOUND'});});
 test('missing criteria do not manufacture a default evaluation definition',async()=>{const f=evaluation({readEvaluationDefinitionRow:async()=>null});await expect(f.app.evaluationDefinition(actor,'missing','role')).rejects.toMatchObject({code:'EVALUATION_DEFINITION_NOT_FOUND'});});
 test('the evaluation year default is supplied explicitly, including leap years',()=>{expect(createEvaluationQuerySchema(2028).parse({})).toEqual({year:2028});expect(createEvaluationQuerySchema(2026).parse({})).toEqual({year:2026});});
});
const aiFacts:EvaluationAiFacts={rows:[{employee:{id:'one'}},{employee:{id:'two'}}],evidence:[{id:'one-evidence',engagementId:'one'},{id:'two-evidence',engagementId:'two'}],canCompensation:false};
const aiPerson=(id:string)=>({engagementId:id,summary:'Evidence reviewed',supportingEvidenceIds:[],contradictions:[],unknowns:['No rating recorded'],suggestions:[]});
describe('Evaluation AI proposals cannot widen evidence or pay authority',()=>{
 test('every selected person must appear exactly once even when evidence is missing',()=>{for(const people of [[aiPerson('one')],[aiPerson('one'),aiPerson('one')],[aiPerson('one'),aiPerson('foreign')]])expect(()=>validateEvaluationAiResult({people},aiFacts)).toThrow(BusinessRuleError);expect(validateEvaluationAiResult({people:[aiPerson('one'),aiPerson('two')]},aiFacts).people).toHaveLength(2);});
 test('a citation belonging to another employee cannot support a proposal',()=>{expect(()=>validateEvaluationAiResult({people:[{...aiPerson('one'),supportingEvidenceIds:['two-evidence']},aiPerson('two')]},aiFacts)).toThrowError(expect.objectContaining({code:'EVALUATION_AI_INVALID_CITATION'}));});
 test('compensation suggestions require authority and never include generated amounts',()=>{const p={...aiPerson('one'),suggestions:[{kind:'compensation_review',text:'Raise to 50000',evidenceIds:['one-evidence']}]},raw={people:[p,aiPerson('two')]};expect(()=>validateEvaluationAiResult(raw,aiFacts)).toThrowError(expect.objectContaining({code:'EVALUATION_AI_PAY_FORBIDDEN'}));expect(()=>validateEvaluationAiResult(raw,{...aiFacts,canCompensation:true})).toThrowError(expect.objectContaining({code:'EVALUATION_AI_PAY_AMOUNT'}));});
});
const packageDraft=packageInput.parse({expectedVersion:0,reason:'Reviewed Company package',definition:{name:'Default',account:'local',groupIds:[],grants:[],tasks:[]}});
function lifecycle(overrides:Partial<PeopleLifecyclePorts<string>>={}){return createPeopleLifecycleApplication(strictPorts<PeopleLifecyclePorts<string>>({authorize:a=>a,...overrides}));}
describe('Lifecycle package mutations use the supplied transaction facts',()=>{
 test('a branch actor cannot create Company access recipes before opening a transaction',async()=>{await expect(lifecycle().savePackage({...actor,branchId:'branch'},packageDraft,'key',false)).rejects.toMatchObject({code:'COMPANY_SCOPE_REQUIRED'});});
 test('transaction-local package versions decide mutation, without consulting outer repository',async()=>{const transaction=strictPorts<PeopleLifecyclePorts<string>>({repository:strictPorts<PeopleLifecycleRepository<string>>({readSavePackagecurrent:async()=>({rows:[{company_id:'company',id:'package',version:2,published_revision:0,definition:packageDraft.definition}],rowCount:1})})}),app=lifecycle({iamActorFromWork:()=>iamActor,iamCommand:async(_a,_key,_operation,_input,_permission,run)=>run(transaction)});await expect(app.savePackage(actor,packageDraft,'key',false)).rejects.toMatchObject({code:'PEOPLE_CHANGED'});});
});
describe('Leave and roster early guards are pure decisions',()=>{
 test('reversed dates and ranges beyond one year fail before policy or staff queries',async()=>{const app=createLeaveSelfServiceApplication(strictPorts<LeaveSelfServicePorts<string>>({}));for(const [startDate,endDate,code] of [['2026-10-02','2026-10-01','LEAVE_DATE_RANGE'],['2026-01-01','2027-01-02','LEAVE_DATE_RANGE']])await expect(app.previewLeave(actor,{leaveTypeId:'annual',startDate,endDate,startSegment:'full',endSegment:'full',handoverNote:''})).rejects.toMatchObject({code});});
 test('an unavailable beta roster cannot open a mutation transaction',async()=>{const app=createPeopleRosterApplication(strictPorts<PeopleRosterPorts<string>>({}));await expect(app.rosterCommand({...actor,beta:true},{action:'week.create',departmentId:'department',weekStart:'2026-10-05'},'key')).rejects.toMatchObject({code:'ROSTER_UNAVAILABLE'});});
});
describe('Directory public projection facts',()=>{
 test('archived fallback is explicit and retains engagement and person identity',async()=>{const archived=vi.fn(async()=>({person_id:'person',engagement_id:'engagement',company_id:'company'})),repository=strictPorts<DirectoryProjectionRepository>({readDirectoryFacts8:async()=>null,readDirectoryFacts9:archived}),app=createDirectoryProjectionApplication({repository,clock:{now:()=>42}});expect(await app.readDirectorySelection(actor,{kind:'person',id:'engagement'},false)).toBeNull();expect(archived).not.toHaveBeenCalled();expect(await app.readDirectorySelection(actor,{kind:'person',id:'engagement'},true)).toEqual({companyId:'company',person:{id:'engagement',personId:'person',engagementId:'engagement',companyId:'company'}});expect(archived).toHaveBeenCalledWith(['company',null,null,null,null],'engagement');});
 test('directory assignment validity uses one injected instant for both bounds',async()=>{const active=vi.fn(async()=>({id:'assignment'})),app=createDirectoryProjectionApplication({repository:strictPorts<DirectoryProjectionRepository>({readDirectoryFacts1:active}),clock:{now:()=>42}});expect(await app.directoryAssignmentActive(actor)).toBe(true);expect(active).toHaveBeenCalledWith('assignment','owner','holding_owner','company','holding',42,42);});
});
test('self-service create and edit prepare their outer resource before opening a transaction, including response replay',async()=>{
 const calls:string[]=[],receipt={id:'leave-key',version:1},commands={replay:async<Result>()=>{calls.push('replay');return receipt as Result;},commit:async<Result>(_a:WorkContext,_key:string,_operation:string,_input:unknown,_id:string,_version:number,result:Result)=>result};
 const transactionPorts=strictPorts<LeaveSelfServicePorts<string>>({commands}),app=createLeaveSelfServiceApplication(strictPorts<LeaveSelfServicePorts<string>>({prepare:async holding=>{expect(holding).toBe('holding');calls.push('prepare');},transaction:async run=>{expect(calls.at(-1)).toBe('prepare');calls.push('transaction');return run(transactionPorts);}}));
 const input={leaveTypeId:'annual',startDate:'2026-10-06',endDate:'2026-10-06',startSegment:'full' as const,endSegment:'full' as const,handoverNote:'Handover recorded',saveOnly:true};
 expect(await app.createSelfServiceLeave(actor,input,'key')).toBe(receipt);expect(await app.editSelfServiceLeave(actor,'leave-key',{...input,expectedVersion:1},'key')).toBe(receipt);expect(calls).toEqual(['prepare','transaction','replay','prepare','transaction','replay']);
});

import {createFinalPayCancellationApplication,type FinalPayCancellationPorts} from '@erpx/people-payroll-server/application/final-pay-cancellation';
import {finalPayCancellationSchema,type FinalPayCancellationSource,type FinalPayCancellationResult} from '@erpx/people-payroll-server/domain/final-pay-cancellation';
function finalPaySource(patch:Partial<FinalPayCancellationSource>={}):FinalPayCancellationSource{return {id:'preparation',companyId:'company',runId:'run',taskId:'task',caseId:'case',engagementId:'engagement',version:2,runVersion:3,taskVersion:2,caseVersion:2,status:'prepared',runStatus:'preview',mode:'final_pay',preparedBy:'owner',assigneeId:'owner',taskStatus:'cancelled',caseStatus:'cancelled',clearanceType:'payroll',reviewed:false,originalPreparation:true,originalParentCancellation:true,noMoneyEffects:true,preparationImage:'{}',runImage:'{}',taskImage:'{}',caseImage:'{}',engagementImage:'{}',childrenImage:'{}',eventsImage:'[]',image:'captured-private-owner-image',...patch};}
const finalPayCancelInput={expectedVersion:2,expectedRunVersion:3,expectedTaskVersion:2,expectedCaseVersion:2,reason:'Close the original preparation after normal HR cancellation'};
function finalPayCancellation(overrides:Partial<FinalPayCancellationPorts>={}){const mutations:import("@erpx/people-payroll-server/application/final-pay-cancellation").FinalPayCancellationMutation[]=[],calls:string[]=[],ports:FinalPayCancellationPorts={clock:{now:()=>42},authorize:(a,permission)=>{calls.push(permission);return a;},currentAuthority:async()=>{calls.push('current');},schemaAvailable:async()=>true,source:async()=>finalPaySource(),replay:async()=>null,commit:async m=>{mutations.push(m);return m.result;},...overrides};return {calls,mutations,app:createFinalPayCancellationApplication(ports)};}
describe('separate final-pay closure after original parent cancellation',()=>{
 test('preserves all source identities and independent review boundaries in a distinct immutable owner result',async()=>{const f=finalPayCancellation(),result=await f.app.cancelFinalPayPreparation(actor,'run',finalPayCancelInput,'actual-key');expect(result).toEqual({id:'preparation',runId:'run',taskId:'task',caseId:'case',status:'cancelled',version:3,runVersion:4,taskVersion:2,caseVersion:2,cancellationId:'final-pay-cancel-event-actual-key'});expect(f.mutations).toEqual([{actor,source:finalPaySource(),input:finalPayCancelInput,key:'actual-key',now:42,result}]);expect(f.calls).toEqual(['payroll.prepare','current']);});
 test('does not discharge an active clearance, normal paid final pay or an unsupported native source',async()=>{for(const patch of [{caseStatus:'scheduled'},{taskStatus:'pending'},{originalParentCancellation:false},{originalPreparation:false},{mode:'production'},{runStatus:'in_review'},{runStatus:'approved'},{runStatus:'posted'},{reviewed:true},{noMoneyEffects:false},{clearanceType:'finance'},{status:'cancelled'}]){const f=finalPayCancellation({source:async()=>finalPaySource(patch)});await expect(f.app.cancelFinalPayPreparation(actor,'run',finalPayCancelInput,'actual-key')).rejects.toMatchObject({code:'FINAL_PAY_CANCELLATION_UNAVAILABLE'});expect(f.mutations).toEqual([]);}});
 test('checks preparation, run, task and lifecycle versions separately without mutating or clearing the task',async()=>{for(const key of ['expectedVersion','expectedRunVersion','expectedTaskVersion','expectedCaseVersion'] as const){const f=finalPayCancellation();await expect(f.app.cancelFinalPayPreparation(actor,'run',{...finalPayCancelInput,[key]:999},'actual-key')).rejects.toMatchObject({code:'FINAL_PAY_CANCELLATION_SOURCE_CHANGED'});expect(f.mutations).toEqual([]);}});
 test('requires original current Company Payroll authority and the actual prepared or assigned owner even for replay',async()=>{const revoked=finalPayCancellation({currentAuthority:async()=>{throw new BusinessRuleError(403,'QUEUED_AUTHORITY_CHANGED','Current original assignment expired');},replay:async()=>{throw Error('replay must not run');}});await expect(revoked.app.cancelFinalPayPreparation(actor,'run',finalPayCancelInput,'actual-key')).rejects.toMatchObject({code:'QUEUED_AUTHORITY_CHANGED'});expect(revoked.mutations).toEqual([]);for(const selected of [{...actor,branchId:'branch'},{...actor,departmentId:'department'}])await expect(finalPayCancellation().app.cancelFinalPayPreparation(selected,'run',finalPayCancelInput,'actual-key')).rejects.toMatchObject({code:'COMPANY_PAYROLL_SCOPE_REQUIRED'});await expect(finalPayCancellation({source:async()=>finalPaySource({preparedBy:'other',assigneeId:'other'})}).app.cancelFinalPayPreparation(actor,'run',finalPayCancelInput,'actual-key')).rejects.toMatchObject({code:'FINAL_PAY_PREPARATION_NOT_FOUND'});});
 test('does not enable a control or write when the reviewed native schema is absent',async()=>{const f=finalPayCancellation({schemaAvailable:async()=>false});expect(await f.app.getFinalPayCancellation(actor,'run')).toMatchObject({schemaAvailable:false,canCancel:false,unavailableReason:'schema-required'});await expect(f.app.cancelFinalPayPreparation(actor,'run',finalPayCancelInput,'actual-key')).rejects.toMatchObject({status:503,code:'FINAL_PAY_CANCELLATION_SCHEMA_REQUIRED'});expect(f.mutations).toEqual([]);for(const body of [{...finalPayCancelInput,companyId:'forged'}, {...finalPayCancelInput,expectedTaskVersion:0},{...finalPayCancelInput,reason:'short'}])expect(finalPayCancellationSchema.safeParse(body).success).toBe(false);});
 test('retains exact lawful historical result after later evidence versions and propagates actual atomic failures',async()=>{const result:FinalPayCancellationResult={id:'preparation',runId:'run',taskId:'task',caseId:'case',status:'cancelled',version:3,runVersion:4,taskVersion:2,caseVersion:2,cancellationId:'final-pay-cancel-event-actual-key'},f=finalPayCancellation({source:async()=>finalPaySource({status:'cancelled',runStatus:'cancelled',version:4,runVersion:4}),replay:async()=>result});expect(await f.app.cancelFinalPayPreparation(actor,'run',finalPayCancelInput,'actual-key')).toBe(result);expect(f.mutations).toEqual([]);const failure=Error('actual deferred source failure'),failed=finalPayCancellation({commit:async()=>{throw failure;}});await expect(failed.app.cancelFinalPayPreparation(actor,'run',finalPayCancelInput,'actual-key')).rejects.toBe(failure);});
});
