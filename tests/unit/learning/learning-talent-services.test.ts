import { describe, expect, it, vi } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { createLearningExecutiveEvidence, createLearningWork } from "@erpx/learning-server/application/learning";
import { learningWorkItems, type LearningAssignment, type LearningRow } from "@erpx/learning-server/domain/learning";
import { readFile } from "node:fs/promises";

type LearningViolation = { status: number; code: string; message: string };
type LearningMutation = { readonly native: unknown };
type LearningCommand = { actor: WorkContext; key: string; operation: string; id: string; input: unknown; version: number; result: Record<string, unknown>; now: number };
type LearningCommandPorts = { authorize(actor: WorkContext, write?: boolean): void; reviewer(actor: WorkContext): void; error(violation: LearningViolation): Error; now(): number; today(): string; replay(actor: WorkContext, key: string, operation: string, id: string, input: unknown): Promise<Record<string, unknown> | null>; commit(command: LearningCommand, mutation: LearningMutation): Promise<Record<string, unknown>> };
type LearningWorkspace = { courses: LearningRow[]; assignments: LearningAssignment[]; people: LearningRow[]; canWrite: boolean; canReview: boolean; actorId: string; purchases?: Record<string,{newWork:boolean;settleExisting:boolean;history:boolean;revision:string}> };
type LearningCertificate = { id: string; handoff_id: string; company_id: string; person_id: string; assignment_id: string; source_assignment_version: number; eligibility_code: string; valid_from: string; expires_on: string | null; evidence_ref: string };
const srcText = (name: string) => readFileSync(resolve(__dirname, "../../../modules/learning/server/src", name), "utf8");

const actor = { userId: "learner", companyId: "company", holdingId: "holding", branchId: "branch", departmentId: "department", modules: ["learning", "talent"], role: "holding_owner" } as WorkContext;
const mutation = { native: "owned-transaction-work" };
function common(): LearningCommandPorts {
  return { authorize: vi.fn(), reviewer: vi.fn(), now: () => 100, today: () => "2026-10-06", error: violation => Object.assign(new Error(violation.message), violation), replay: vi.fn(async () => null), commit: vi.fn(async command => command.result) };
}
const assignment: LearningAssignment & { required_for: string | null } = { id: "assignment", version: 4, status: "in_progress", learner_id: "learner", created_by: "reviewer", updated_at: 1, learner_eligible: 1, attendance: null, score_bps: null, result_evidence: null, required_for: "safety", course_title: "Safety", learner_name: "Learner", due_date: "2026-10-10" };
const workspace: LearningWorkspace = { courses: [], assignments: [assignment], people: [], actorId: "learner", canWrite: true, canReview: true };
const complete = { action: "complete", expectedVersion: 4, reason: "Completed safely", attendance: "attended", scoreBps: 9000, evidence: "Certificate reference", attachmentSetIds: ["evidence-set"] };
const certificate: LearningCertificate = { id: "certificate", handoff_id: "handoff", company_id: "company", person_id: "person", assignment_id: "assignment", source_assignment_version: 5, eligibility_code: "safety", valid_from: "2026-10-01", expires_on: null, evidence_ref: "evidence" };
const election = { id: "election", person_id: "person", learning_certificate_id: "certificate", effective_from: "2026-10-06", plan_id: "plan" };

describe("Learning lifecycle with injected owner ports", () => {
  it("preserves completion state rules and terminal work projection", () => {
    expect(learningWorkItems(actor, [{ ...assignment, status: "completed" }])[0]).toMatchObject({ queue: "completed", canAct: false });
    expect(learningWorkItems(actor, [{ ...assignment, learner_eligible: 0 }])[0].blocker).toContain("no longer eligible");
  });
  it("does not expose evidence outside the authorized workspace", async () => {
    const nil = vi.fn(async () => null);
    const completions = vi.fn(async () => null);
    await expect(createLearningExecutiveEvidence({ authorize: vi.fn(), error: common().error, completions, overdue: nil })(actor, "learning-completions", "event")).rejects.toMatchObject({ code: "EVIDENCE_FILTER_REQUIRED" });
    expect(completions).not.toHaveBeenCalled();
  });
  it("preserves work reads and hides work without module access", async () => {
    const workspaceRead = vi.fn(async () => workspace);
    expect(await createLearningWork({ workspace: workspaceRead })({ ...actor, modules: [] })).toEqual([]); expect(workspaceRead).not.toHaveBeenCalled();
  });
  it("retires the TS course/assignment/detail factories in favour of the native owner", () => {
    const app = srcText("application/learning.ts");
    for (const name of ["createLearningWorkspace", "createChangeLearningCourse", "createChangeLearningAssignment", "createLearningDetail", "LearningActionFacts"]) expect(app).not.toContain(name);
    expect(srcText("domain/learning.ts")).not.toContain("learningActionAllowed");
    const rust = srcText("domain/learning.rs");
    expect(rust).toContain("LEARNING_COURSE_NOT_FOUND");
    expect(rust).toContain("LEARNING_ASSIGNMENT_NOT_FOUND");
  });
});

describe("Learning certificate consumption and revocation", () => {
  it("retires the TS eligibility factories in favour of the native owner", () => {
    expect(() => srcText("application/eligibility.ts")).toThrow();
    expect(() => srcText("domain/eligibility.ts")).toThrow();
    const rust = srcText("domain/eligibility_facts.rs");
    expect(rust).toContain("BENEFIT_LEARNING_ELIGIBILITY_REQUIRED");
    expect(rust).toContain("BENEFIT_LEARNING_CERTIFICATE_EXPIRED");
  });
});

describe("Talent recruitment lifecycle with injected semantic ports", () => {
  it("retires the TS talentWorkItems export (native talent_work owns the mapping)", async () => {
    // The TS domain file itself is deleted, not just the export.
    await expect(readFile(new URL("../../../modules/talent/server/src/domain/talent.ts", import.meta.url), "utf8")).rejects.toThrow();
    const rs = await readFile(new URL("../../../modules/talent/server/src/domain/talent_work.rs", import.meta.url), "utf8");
    expect(rs).toContain("pub fn talent_work_items(");
  });
  it("retires the TS createTalentWork and talentWork exports (native talent_work owns the composition)", async () => {
    await expect(readFile(new URL("../../../modules/talent/server/src/application/talent.ts", import.meta.url), "utf8")).rejects.toThrow();
    await expect(readFile(new URL("../../../modules/talent/server/src/public/talent.ts", import.meta.url), "utf8")).rejects.toThrow();
    await expect(readFile(new URL("../../../modules/talent/server/src/adapters/talent.ts", import.meta.url), "utf8")).rejects.toThrow();
    const work = await readFile(new URL("../../../modules/talent/server/src/application/talent_work.rs", import.meta.url), "utf8");
    expect(work).toContain("pub async fn talent_work");
    const workspace = await readFile(new URL("../../../modules/talent/server/src/application/talent_workspace.rs", import.meta.url), "utf8");
    expect(workspace).toContain("pub async fn talent_workspace");
  });
});

import {createElement,isValidElement,type ReactNode} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
vi.mock('next/navigation',()=>({useRouter:()=>({push:vi.fn(),replace:vi.fn(),refresh:vi.fn()}),usePathname:()=>'/holdings/holding/knowledge/learning/assignments',useSearchParams:()=>new URLSearchParams()}));
const sourcePage=vi.hoisted(()=>({host:'people-dev-erpx.jesadakorn.com',hire:vi.fn(),privacy:vi.fn(),privacyCommand:vi.fn(),learning:vi.fn(),talent:vi.fn(),learningActor:undefined as WorkContext|undefined}));
vi.mock('next/headers',()=>({headers:async()=>new Headers({host:sourcePage.host,'x-product-host':'people'})}));
vi.mock("@erpx/identity-access-server/public/authorization",()=>({requireWorkContext:async()=>sourcePage.learningActor??sourceActor,publicScope:(value:WorkContext)=>value.scope}));
vi.mock("@erpx/platform-workplace/lib/native-learning",()=>({nativeLearningDetailPage:sourcePage.learning,nativeLearningWorkspacePage:sourcePage.learning}));
vi.mock("@erpx/talent-server/public/native-talent-detail-page",()=>({nativeTalentDetailPage:sourcePage.talent}));
vi.mock("@erpx/talent-ui/public/native-talent-page",()=>({nativeTalentAvailable:()=>false,nativeTalentLifecycleAvailable:()=>false,nativeTalentLifecycleCommand:vi.fn(),nativeCandidatePrivacyCommand:sourcePage.privacyCommand,nativeTalentRequisitionCommand:vi.fn(async()=>undefined),nativeTalentWorkspace:vi.fn(async()=>undefined),nativeTalentFailure:()=>undefined}));
vi.mock("@erpx/people-payroll-server/public/people-handoffs",async()=>({...await import('@erpx/people-payroll-server/domain/people-handoffs')}));
vi.mock("@erpx/people-payroll-server/public/hire-handoff-workspace",()=>({hireHandoffWorkspace:sourcePage.hire}));
vi.mock("@erpx/talent-server/public/candidate-privacy-workspace",()=>({candidatePrivacyWorkspace:sourcePage.privacy}));
vi.mock("@erpx/work-projection-server/public/page-error",()=>({pageError:(error:unknown)=>{throw error;}}));
it('retires the TS detail factory; the native owner gates detail history',()=>{expect(srcText('application/learning.ts')).not.toContain('createLearningDetail');expect(srcText('domain/learning.rs')).toContain('LEARNING_ASSIGNMENT_NOT_FOUND');});

import {TalentConsole} from '@erpx/talent-ui/components/talent-console';
import {HireHandoffEditor} from '@erpx/talent-ui/components/hire-handoff-editor';
import {createTalentAttempts,talentCommandAllowed,talentFormUnchanged,validTalentReceipt,sendTalentCommand,type TalentAttempt} from '@erpx/talent-ui/lib/command';
import {validHireReceipt,sendTalentHireCommand} from '@erpx/talent-ui/lib/hire-command';
import {talentHireSourceEntry} from '@erpx/talent-server/public/rules/product-entry';
const talentPurchase=(newWork=true,settleExisting=true)=>Object.fromEntries(['recruit.positions','recruit.candidates','recruit.applications','recruit.offers'].map(capability=>[capability,{newWork,settleExisting,history:true,revision:'minimal-owner-capability-revision'}]));
const talentSource={requisitions:[{id:'req',company_id:'company',branch_id:'branch',department_id:null,job_title:'Reviewed role',openings:1,target_start_date:'2026-11-01',description:'Reviewed role',status:'draft',version:1,created_by:'author',reviewed_by:null,created_at:1,updated_at:1},{id:'self',company_id:'company',branch_id:'branch',department_id:null,job_title:'Own draft',openings:1,target_start_date:'2026-11-01',description:'Own draft',status:'draft',version:1,created_by:'reviewer',reviewed_by:null,created_at:1,updated_at:1},{id:'open',company_id:'company',branch_id:'branch',department_id:null,job_title:'Existing open role',openings:1,target_start_date:'2026-11-01',description:'Existing open role',status:'open',version:3,created_by:'author',reviewed_by:null,created_at:1,updated_at:1}],applications:[],candidates:[],people:[{id:'reviewer',name:'Current recruiter'}],actorId:'reviewer',canWrite:true,canReview:true,purchases:talentPurchase()};
const talentDetailSource={application:{id:'actual-application',candidate_name:'Private candidate',status:'applied',version:2,created_by:'author',owner_id:'reviewer'},proposal:null,offer:null,handoff:null,history:[],actorId:'reviewer',canWrite:true,canReview:true as const,canManageDocuments:true,offerDocumentsEditable:true,owners:[{id:'reviewer',name:'Current recruiter'}],purchases:talentPurchase()};
function talentHtml(data=talentSource){return renderToStaticMarkup(createElement(TalentConsole,{base:'/holdings/holding',data}));}
function talentDetailHtml(detail:Parameters<typeof TalentConsole>[0]['detail']){return renderToStaticMarkup(createElement(TalentConsole,{base:'/holdings/holding',detail}));}
describe('Recruitment owner presentation, exact receipts and retained submitted drafts',()=>{
 it('requires active new-work access and retains bounded requisition closure without offering self-review',()=>{const html=talentHtml();expect(html).toContain('Draft requisition');expect(html).toContain('Record candidate consent');expect(html).toContain('Create application');expect(html).toContain('Approve requisition · Reviewed role');expect(html).not.toContain('Approve requisition · Own draft');const draining=talentHtml({...talentSource,purchases:talentPurchase(false,true)});expect(draining).not.toContain('Draft requisition');expect(draining).not.toContain('Create application');expect(draining).not.toContain('Approve requisition');expect(draining).toContain('Reject requisition · Reviewed role');expect(draining).toContain('Cancel requisition · Own draft');expect(draining).toContain('Close requisition · Existing open role');expect(talentHtml({...talentSource,canWrite:false})).not.toContain('Approve requisition');expect(talentHtml({...talentSource,purchases:{}})).not.toContain('Draft requisition');});
 it('preserves actual application actions and separates interview/proposal progress from withdrawal and reassignment',()=>{expect(talentDetailHtml(talentDetailSource)).toContain('Schedule interview');const draining=talentDetailHtml({...talentDetailSource,purchases:talentPurchase(false,true)});expect(draining).not.toContain('Schedule interview');expect(draining).toContain('Withdraw application');expect(draining).toContain('Reassign application');expect(talentDetailHtml({...talentDetailSource,purchases:talentPurchase(false,false)})).not.toContain('Withdraw application');const proposal={id:'actual-proposal',status:'submitted',version:1,submitted_by:'author'};const review=talentDetailHtml({...talentDetailSource,application:{...talentDetailSource.application,status:'interview'},proposal,purchases:talentPurchase(false,true)});expect(review).not.toContain('Independently accept proposal');expect(review).toContain('Independently reject proposal');expect(talentDetailHtml({...talentDetailSource,proposal:{...proposal,submitted_by:'reviewer'}})).not.toContain('Independently reject proposal');});
 it('permits existing sent-offer acceptance and decline while draining and keeps independent offer review intact',()=>{const offer={id:'actual-offer',status:'sent',version:3,created_by:'author'},draining=talentDetailHtml({...talentDetailSource,offer,purchases:talentPurchase(false,true)});expect(draining).toContain('Record candidate acceptance');expect(draining).toContain('Record candidate decline');expect(draining).toContain('Withdraw offer');expect(talentDetailHtml({...talentDetailSource,offer:{...offer,status:'draft',created_by:'reviewer'}})).not.toContain('Independently approve offer');expect(talentCommandAllowed({entity:'offer',action:'accept-offer'},talentPurchase(false,true))).toBe(true);expect(talentCommandAllowed({entity:'offer',action:'send'},talentPurchase(false,true))).toBe(false);expect(talentCommandAllowed({entity:'unknown'},undefined)).toBe(false);});
 it('validates every original Recruitment creation identity and exact transition version before acknowledgement',()=>{for(const entity of ['requisition','candidate','application','proposal','offer']){const attempt:TalentAttempt={body:JSON.stringify({entity}),key:'native-key',context:'original-role'},id=`talent-${entity==='requisition'?'req':entity}-native-key`;expect(validTalentReceipt(attempt,{id,version:1})).toBe(true);expect(validTalentReceipt(attempt,{id:'another-source',version:1})).toBe(false);expect(validTalentReceipt(attempt,{id,version:2})).toBe(false);const change={...attempt,body:JSON.stringify({entity,id:'actual-owner-id',expectedVersion:4})};expect(validTalentReceipt(change,{id:'actual-owner-id',version:5})).toBe(true);expect(validTalentReceipt(change,{id:'actual-owner-id',version:4})).toBe(false);}expect(validTalentReceipt({body:'{"entity":"unknown"}',key:'k',context:'role'},{id:'talent-unknown-k',version:1})).toBe(false);});
 it('retains one unresolved body, key, application and workspace, leaving later edits dirty',()=>{const commands=createTalentAttempts(),attempt:TalentAttempt={body:'{"entity":"application","id":"actual-application","action":"withdraw","expectedVersion":2}',key:'original-key',context:'original-role',applicationId:'actual-application'};commands.unresolved(attempt);expect(commands.select({...attempt,key:'replacement-key'},'original-role')).toBe(attempt);expect(()=>commands.select({...attempt,applicationId:'another-source'},'original-role')).toThrow('submitted');expect(()=>commands.select({...attempt,body:'changed draft'},'original-role')).toThrow('submitted');expect(()=>commands.select(attempt,'another-role')).toThrow('workspace changed');const form={isConnected:true,getAttribute:()=> 'later-edit'} as unknown as HTMLFormElement;expect(talentFormUnchanged({form,formEditVersion:'submitted-edit'})).toBe(false);expect(talentFormUnchanged({form,formEditVersion:'later-edit'})).toBe(true);commands.resolved();expect(commands.retry()).toBeNull();});
 it('uses the original explicit command acknowledgement path without trusting the current browser suffix',async()=>{const send=vi.fn(async()=>new Response('{}')),attempt:TalentAttempt={body:'{"entity":"proposal","applicationId":"actual-application","applicationVersion":2}',key:'original-key',context:'original-role',applicationId:'actual-application'};await sendTalentCommand('/holdings/holding',attempt,send);expect(send).toHaveBeenCalledWith('/api/v1/holdings/holding/talent',expect.objectContaining({body:attempt.body,headers:{'Content-Type':'application/json','Idempotency-Key':'original-key'}}),undefined,'caller');});
});
const handoffSource={handoff:{id:'actual-handoff',applicationId:'actual-application',offerVersion:4,candidateVersion:1,legalName:'Accepted candidate',email:'candidate@example.test',jobTitle:'Reviewed role',currency:'THB',baseAmountMinor:4500000,startDate:'2026-11-01'},receipt:null,payGroups:[{id:'same-currency-group',name:'Monthly group',currency:'THB',frequency:'monthly'}],people:[],canConsume:true,purchase:{newWork:false,settleExisting:true,history:true,revision:'minimal-source-revision'}};
describe('Exact accepted-hire source presentation and receipt contract',()=>{
 it('exposes bounded original HR intake under draining Recruitment without creating a general People control',()=>{const html=renderToStaticMarkup(createElement(HireHandoffEditor,{base:'/holdings/holding',data:handoffSource}));expect(html).toContain('Consume accepted hire');expect(html).toContain('45000.00');expect(html).not.toContain('Create person');expect(renderToStaticMarkup(createElement(HireHandoffEditor,{base:'/holdings/holding',data:{...handoffSource,purchase:{...handoffSource.purchase,settleExisting:false}}}))).not.toContain('Consume accepted hire');expect(renderToStaticMarkup(createElement(HireHandoffEditor,{base:'/holdings/holding',data:{...handoffSource,canConsume:false}}))).not.toContain('Consume accepted hire');});
 it('permits explicit reconciliation only for the exact unique active identity and preserves consumed history',()=>{const person={id:'same-email-person',legal_name:'Existing identity',version:3,status:'active',merged_into_id:null},props={base:'/holdings/holding',data:{...handoffSource,people:[person]}};expect(renderToStaticMarkup(createElement(HireHandoffEditor,props))).toContain('Consume accepted hire');expect(renderToStaticMarkup(createElement(HireHandoffEditor,{...props,data:{...props.data,people:[person,{...person,id:'conflicting-person'}]}}))).not.toContain('Consume accepted hire');const receipt={id:'hire-consumption-key',person_id:'person-hire-key',engagement_id:'engagement-hire-key',compensation_id:'compensation-hire-key',source_offer_version:4,source_candidate_version:1,created_at:100};const html=renderToStaticMarkup(createElement(HireHandoffEditor,{base:'/holdings/holding',data:{...handoffSource,canConsume:false,receipt,payGroups:[],people:[]}}));expect(html).toContain('hire-consumption-key');expect(html).not.toContain('Consume accepted hire');});
 it('validates every original HR result identifier and matching reconciliation before clearing an attempt',async()=>{const attempt:TalentAttempt={body:'{"handoffId":"actual-handoff"}',key:'native-key',context:'hr-role'},result={id:'hire-consumption-native-key',handoffId:'actual-handoff',personId:'person-hire-native-key',engagementId:'engagement-hire-native-key',compensationId:'compensation-hire-native-key',status:'consumed',version:1,reconciled:false};expect(validHireReceipt(attempt,result)).toBe(true);for(const field of ['id','handoffId','personId','engagementId','compensationId'])expect(validHireReceipt(attempt,{...result,[field]:'another-source'})).toBe(false);expect(validHireReceipt(attempt,{...result,status:'pending'})).toBe(false);expect(validHireReceipt({...attempt,body:'{"handoffId":"actual-handoff","reconcilePersonId":"existing-person"}'},{...result,personId:'existing-person',reconciled:true})).toBe(true);const send=vi.fn(async()=>new Response('{}'));await sendTalentHireCommand('/holdings/holding',attempt,send);expect(send).toHaveBeenCalledWith('/api/v1/holdings/holding/people/hire-handoffs/consume',expect.objectContaining({body:attempt.body}),undefined,'caller');});
 it('parses only canonical exact existing HR handoffs without admitting collections, creations or encoded traversal',()=>{expect(talentHireSourceEntry('people-organization/people/hire-handoffs/actual-handoff')).toEqual({id:'actual-handoff'});expect(talentHireSourceEntry('people-organization/people/hire-handoffs/actual-handoff/overview')).toEqual({id:'actual-handoff'});for(const path of ['people-organization/people/hire-handoffs','people-organization/people/hire-handoffs/new','people-organization/people/hire-handoffs/consume','people-organization/people/hire-handoffs/../','people-organization/people/hire-handoffs/%2e%2e','people-organization/people/hire-handoffs/source%2Fprivate','people-organization/people/hire-handoffs/actual-handoff?company=other','people-organization/people/hire-handoffs/actual-handoff/edit'])expect(talentHireSourceEntry(path)).toBeNull();});
});

import {CandidatePrivacyEditor} from '@erpx/talent-ui/components/candidate-privacy-editor';
import {talentCandidatePrivacySourceEntry} from '@erpx/talent-server/public/rules/product-entry';
import {talentProductPresentationOptions} from '@erpx/talent-server/public/product-presentation-request';
import {HireHandoffPage} from '@erpx/talent-ui/components/hire-handoff-page';
import {CandidatePrivacyPage} from '@erpx/talent-ui/components/candidate-privacy-page';
const sourceActor:WorkContext={holdingId:'holding',holdingSlug:'holding',holdingName:'Actual Holding',companyId:'company',branchId:null,departmentId:null,userId:'source-company-reviewer',name:'Source reviewer',email:'reviewer@example.test',assignmentId:'private-assignment-marker',role:'holding_owner',assignmentScope:'holding',inherited:false,modules:['people'],assignments:[],workspaces:[],scope:{kind:'holding',holdingId:'holding',holdingSlug:'holding',holdingName:'Actual Holding',companyId:'company'}};
function productSourceEnvironment(){vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_ENVIRONMENT','local');}
describe('Actual Talent source-only Server product presentation',()=>{
 it('tightens only the configured People hire host and Recruit privacy host while preserving Console requests',async()=>{
  productSourceEnvironment();try{for(const [host,hire,privacy] of [['people-dev-erpx.jesadakorn.com',true,false],['recruit-dev-erpx.jesadakorn.com',false,true],['console-dev-erpx.jesadakorn.com',false,false],['evil.test',false,false]] as const){sourcePage.host=host;expect(await talentProductPresentationOptions('hire',new Headers({host}))).toEqual(hire?{strictProduct:true}:{});expect(await talentProductPresentationOptions('candidate-privacy',new Headers({host}))).toEqual(privacy?{strictProduct:true}:{});}sourcePage.host='people-dev-erpx.jesadakorn.com';vi.stubEnv('ERPX_PRODUCT_ROUTING','disabled');expect(await talentProductPresentationOptions('hire',new Headers({host:sourcePage.host}))).toEqual({});}finally{vi.unstubAllEnvs();}
 });
 it('renders the original exact accepted-hire editor through strict People-host native reader without Company directory navigation',async()=>{
  productSourceEnvironment();try{sourcePage.host='people-dev-erpx.jesadakorn.com';sourcePage.hire.mockReset();sourcePage.hire.mockResolvedValue(handoffSource);const html=renderToStaticMarkup(await HireHandoffPage({params:Promise.resolve({holdingSlug:'holding',id:'actual-handoff'})}));expect(sourcePage.hire).toHaveBeenCalledExactlyOnceWith(sourceActor,'actual-handoff',{strictProduct:true});expect(html).toContain('Accepted hire handoff');expect(html).toContain('Consume accepted hire');expect(html).not.toContain('Create person');expect(html).not.toContain('private-assignment-marker');sourcePage.host='console-dev-erpx.jesadakorn.com';await HireHandoffPage({params:Promise.resolve({holdingSlug:'holding',id:'actual-handoff'})});expect(sourcePage.hire).toHaveBeenLastCalledWith(sourceActor,'actual-handoff',{});}finally{vi.unstubAllEnvs();}
 });
 it('renders only original candidate privacy metadata through strict Recruit-host native reader',async()=>{
  productSourceEnvironment();try{sourcePage.host='recruit-dev-erpx.jesadakorn.com';sourcePage.privacy.mockReset();sourcePage.privacy.mockResolvedValue(privacySource);const html=renderToStaticMarkup(await CandidatePrivacyPage({params:Promise.resolve({holdingSlug:'holding',id:'actual-private-candidate'})}));expect(sourcePage.privacy).toHaveBeenCalledExactlyOnceWith(sourceActor,'actual-private-candidate',{strictProduct:true});expect(html).toContain('Candidate privacy');expect(html).toContain('Preserve candidate contact');expect(html).not.toMatch(/@example|Consent evidence|Legal name|Phone|private-assignment-marker/);sourcePage.host='console-dev-erpx.jesadakorn.com';await CandidatePrivacyPage({params:Promise.resolve({holdingSlug:'holding',id:'actual-private-candidate'})});expect(sourcePage.privacy).toHaveBeenLastCalledWith(sourceActor,'actual-private-candidate',{});}finally{vi.unstubAllEnvs();}
 });
});
const privacySource={candidate:{id:'actual-private-candidate',status:'active',version:1,retentionUntil:'2027-09-30',privacyHold:false},actions:{hold:true,release:false,withdraw:true,erase:false},history:[],purchase:{newWork:false,settleExisting:true,history:true,revision:'minimal-privacy-source-revision'}};
describe('Bounded Company candidate privacy without contact disclosure',()=>{
 it('pins the native candidate-privacy dispatch after the TS talent POST deletion',()=>{
  // Justification: the TS singular talent POST handler and its app
  // re-export are deleted; the native dispatcher
  // (talent_dispatcher_http_router, mounted in composition) is now the
  // only implementation of POST /api/v1/holdings/{holdingSlug}/talent
  // and covers origin/key/body validation in its own Rust tests (see
  // tests/unit/talent/talent-route-gone.test.ts). Vitest cannot invoke
  // the Rust router, so this case pins the same native contract by
  // source instead of importing the deleted handler.
  const root=resolve(__dirname,'../../..'),read=(p:string)=>readFileSync(resolve(root,p),'utf8');
  expect(existsSync(resolve(root,'products/recruit/ui/src/routes/api/v1/holdings/[holdingSlug]/talent/route.ts'))).toBe(false);
  expect(existsSync(resolve(root,'apps/recruit/src/app/api/v1/holdings/[holdingSlug]/talent/route.ts'))).toBe(false);
  const d=read('modules/talent/server/src/adapters/talent_dispatcher_http.rs');
  expect(d).toContain('pub fn talent_dispatcher_http_router(');
  expect(d).toContain('post(exact_talent_command)');
  // Malformed and non-object JSON bodies fail closed in strict_body.
  expect(d).toContain('async fn strict_body');
  expect(d).toContain('serde_json::from_slice(&bytes).map_err(|_| malformed())?');
  expect(d).toContain('if !value.is_object()');
  // A foreign Origin is forbidden; a missing Idempotency-Key is rejected.
  expect(d).toContain('"ORIGIN_FORBIDDEN"');
  expect(d).toContain('FailureKind::Forbidden => StatusCode::FORBIDDEN');
  expect(d).toContain('"COMMAND_KEY_REQUIRED"');
  // Only the exact candidate-privacy command is dispatched: exactly
  // entity/id/action/expectedVersion/reason, a registered privacy action,
  // otherwise 422 VALIDATION_FAILED (extra keys such as companyId fail).
  expect(d).toContain('"candidate-privacy" => dispatch_candidate_privacy');
  expect(d).toContain('const PRIVACY_ACTIONS: [&str; 4] = ["hold", "release", "withdraw", "erase"]');
  expect(d).toContain('let keys_exact = object.len() == 5');
  expect(d).toContain('["entity", "id", "action", "expectedVersion", "reason"]');
  expect(d).toContain('validation_failed("Review the candidate privacy request.")');
  // The accepted command forwards entity/id-stripped fields with the
  // original Idempotency-Key and answers private, no-store.
  expect(d).toContain('TalentLifecycleHttpCommand::CandidatePrivacyChange');
  expect(d).toContain('"action": body.get("action")');
  expect(d).toContain('"expectedVersion": body.get("expectedVersion")');
  expect(d).toContain('"reason": body.get("reason")');
  expect(d).toContain('idempotency_key: key.to_owned()');
  expect(d).toContain('(header::CACHE_CONTROL, "private, no-store")');
  // Composition mount, gateway path, lifecycle privacy branch, and the
  // browser sender still targeting the exact singular path.
  const composition=read('platform/composition/src/private_development_api.rs');
  expect(composition).toContain('erpx_talent_server::public::talent_dispatcher_http::talent_dispatcher_http_router(');
  expect(composition).toContain('talent_dispatcher_targets.push(');
  const paths=JSON.parse(read('scripts/local/native-api-paths.json')) as {holdingPaths:{method:string;path:string}[]};
  expect(paths.holdingPaths).toContainEqual({method:'POST',path:'talent'});
  expect(read('modules/talent/server/src/adapters/talent_http.rs')).toContain('get(read_candidate_privacy).post(change_candidate_privacy)');
  expect(read('modules/talent/ui/src/lib/command.ts')).toContain('send(`/api/v1${base}/talent`');
 });
 it('offers original preservation and withdrawal separately from independent erasure and retained history',()=>{const html=renderToStaticMarkup(createElement(CandidatePrivacyEditor,{base:'/holdings/holding',data:privacySource}));expect(html).toContain('Preserve candidate contact');expect(html).toContain('Withdraw recruitment processing');expect(html).not.toContain('Independently erase withdrawn contact');const historyOnly=renderToStaticMarkup(createElement(CandidatePrivacyEditor,{base:'/holdings/holding',data:{...privacySource,purchase:{...privacySource.purchase,settleExisting:false}}}));expect(historyOnly).toContain('Preserve candidate contact');expect(historyOnly).not.toContain('Withdraw recruitment processing');expect(html).not.toMatch(/@example|Consent evidence|Legal name|Phone/);});
 it('keeps original hold and independent reviewer state in every rendered action',()=>{const held=renderToStaticMarkup(createElement(CandidatePrivacyEditor,{base:'/holdings/holding',data:{...privacySource,candidate:{...privacySource.candidate,status:'withdrawn',privacyHold:true},actions:{hold:false,release:true,withdraw:false,erase:false}}}));expect(held).toContain('Release candidate preservation hold');expect(held).not.toContain('Independently erase withdrawn contact');const independent=renderToStaticMarkup(createElement(CandidatePrivacyEditor,{base:'/holdings/holding',data:{...privacySource,candidate:{...privacySource.candidate,status:'withdrawn'},actions:{hold:false,release:false,withdraw:false,erase:true}}}));expect(independent).toContain('Independently erase withdrawn contact');});
 it('retains immutable decision metadata after contact erasure while hiding all mutation triggers',()=>{const html=renderToStaticMarkup(createElement(CandidatePrivacyEditor,{base:'/holdings/holding',data:{...privacySource,candidate:{...privacySource.candidate,status:'erased',version:5},actions:{hold:false,release:false,withdraw:false,erase:false},history:[{id:'retained-decision',action:'erase',candidate_version:5,created_at:100}]}}));expect(html).toContain('Revision 5');expect(html).not.toContain('Independently erase withdrawn contact');expect(html).not.toContain('Withdraw recruitment processing');});
 it('validates the exact original privacy action result and uses history only for preservation/destruction',()=>{for(const action of ['hold','release','withdraw','erase']){const attempt:TalentAttempt={body:JSON.stringify({entity:'candidate-privacy',id:'actual-private-candidate',action,expectedVersion:4}),key:'same-key',context:'same-company-role'},receipt={id:'actual-private-candidate',version:5,status:action==='withdraw'?'withdrawn':action==='erase'?'erased':'active',privacyHold:action==='hold'};expect(validTalentReceipt(attempt,receipt)).toBe(true);expect(validTalentReceipt(attempt,{...receipt,id:'foreign-candidate'})).toBe(false);expect(validTalentReceipt(attempt,{...receipt,version:4})).toBe(false);const purchase={'recruit.candidates':{newWork:false,settleExisting:false,history:true,revision:'retained'}};expect(talentCommandAllowed({entity:'candidate-privacy',action},purchase)).toBe(action!=='withdraw');}expect(validTalentReceipt({body:'{"entity":"candidate-privacy","id":"c","action":"erase","expectedVersion":4}',key:'same-key',context:'role'},{id:'c',version:5,status:'erased',privacyHold:true})).toBe(false);});
 it('parses only the exact canonical privacy source and rejects contact pages, collections and encoded traversal',()=>{expect(talentCandidatePrivacySourceEntry('people-organization/talent/candidates/actual-private-candidate/privacy')).toEqual({id:'actual-private-candidate'});expect(talentCandidatePrivacySourceEntry('people-organization/talent/candidates/actual-private-candidate/privacy/overview')).toEqual({id:'actual-private-candidate'});for(const path of ['people-organization/talent/candidates','people-organization/talent/candidates/new/privacy','people-organization/talent/candidates/%2e%2e/privacy','people-organization/talent/candidates/actual-private-candidate','people-organization/talent/records/talent_candidate/actual-private-candidate','people-organization/talent/candidates/actual-private-candidate/privacy?company=foreign'])expect(talentCandidatePrivacySourceEntry(path)).toBeNull();});
});

function actualLearningDocumentProps(node:ReactNode,panels:{targetType:string;targetId:string;editable:boolean;expectedTargetVersion:number}[]=[]){
 if(Array.isArray(node)){for(const child of node)actualLearningDocumentProps(child,panels);return panels;}
 if(isValidElement<{children?:ReactNode;targetType?:string;targetId?:string;editable?:boolean;expectedTargetVersion?:number}>(node)){
  const p=node.props;if(p.targetType&&p.targetId&&typeof p.editable==='boolean'&&typeof p.expectedTargetVersion==='number')panels.push({targetType:p.targetType,targetId:p.targetId,editable:p.editable,expectedTargetVersion:p.expectedTargetVersion});
  actualLearningDocumentProps(p.children,panels);
 }
 return panels;
}


import TalentApplicationPage from '@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/talent/[id]/screen';
it('actual Recruit-only accepted-offer presenter keeps pending HR delivery files read only without hiding retained documents or the original HR handoff',async()=>{
 sourcePage.learningActor=sourcePresentationActor(['talent'],['records.read','records.write','records.review','talent.documents.read','talent.documents.manage']);sourcePage.talent.mockReset();sourcePage.talent.mockResolvedValue({...talentDetailSource,application:{...talentDetailSource.application,candidate_id:'actual-private-candidate',candidate_version:2,status:'accepted'},offer:{id:'actual-offer',status:'accepted',version:5},handoff:{id:'actual-hire',source_offer_version:5},offerDocumentsEditable:false});
 try{const page=await TalentApplicationPage({params:Promise.resolve({holdingSlug:'holding',id:'actual-application'})}),panels=actualLearningDocumentProps(page);
  expect(sourcePage.talent).toHaveBeenCalledExactlyOnceWith(sourcePage.learningActor,'actual-application');
  expect(panels).toContainEqual({targetType:'talent_candidate',targetId:'actual-private-candidate',expectedTargetVersion:2,editable:true});
  expect(panels).toContainEqual({targetType:'talent_offer',targetId:'actual-offer',expectedTargetVersion:5,editable:false});
  expect(JSON.stringify(page)).toContain('/people-organization/people/hire-handoffs/actual-hire');expect(JSON.stringify(page)).not.toContain('private-assignment-marker');
 }finally{sourcePage.learningActor=undefined;}
});


it.each([
 {name:'ordinary reviewed offer',status:'approved',offerDocumentsEditable:true,purchases:talentPurchase(),canManageDocuments:true,editable:true},
 {name:'consumed accepted offer while draining',status:'accepted',offerDocumentsEditable:true,purchases:talentPurchase(false,true),canManageDocuments:true,editable:true},
 {name:'retained history after HR delivery',status:'accepted',offerDocumentsEditable:true,purchases:talentPurchase(false,false),canManageDocuments:true,editable:false},
 {name:'authorized owner history without document management',status:'accepted',offerDocumentsEditable:false,purchases:talentPurchase(),canManageDocuments:false,editable:false},
])('actual Recruit-only offer presenter preserves original document access for $name',async({status,offerDocumentsEditable,purchases,canManageDocuments,editable})=>{
 const selectedActor=sourcePresentationActor(['talent'],['records.read','records.write','records.review','talent.documents.read',...(canManageDocuments?['talent.documents.manage']:[])]);sourcePage.learningActor=selectedActor;sourcePage.talent.mockReset();sourcePage.talent.mockResolvedValue({...talentDetailSource,canManageDocuments,application:{...talentDetailSource.application,candidate_id:'actual-private-candidate',candidate_version:2},offer:{id:'actual-offer',status,version:5},handoff:null,offerDocumentsEditable,purchases});
 try{const panels=actualLearningDocumentProps(await TalentApplicationPage({params:Promise.resolve({holdingSlug:'holding',id:'actual-application'})}));expect(panels).toContainEqual({targetType:'talent_offer',targetId:'actual-offer',expectedTargetVersion:5,editable});expect(selectedActor.modules).toEqual(['talent']);}finally{sourcePage.learningActor=undefined;}
});
import {AccountPreferencesContext} from '@erpx/identity-access-ui/components/account-preferences-context';
it.each(['en','th'] as const)('actual Recruit console explains pending HR delivery in the current %s preference without offering new rights',language=>{
 const detail={...talentDetailSource,application:{...talentDetailSource.application,status:'accepted'},offer:{id:'actual-offer',status:'accepted',version:5},handoff:{id:'actual-hire'},offerDocumentsEditable:false},state={key:'a'.repeat(64),preference:{language,appearance:'system' as const,version:1},revision:0,pending:false,error:''},html=renderToStaticMarkup(createElement(AccountPreferencesContext.Provider,{value:state},createElement(TalentConsole,{base:'/holdings/holding',detail})));
 expect(html).toContain('role="status"');expect(html).toContain(language==='th'?'ยืนยันการรับมอบผู้เข้าทำงานเดิมโดย HR':'until the original HR hire delivery is confirmed');expect(html).not.toContain('Consume accepted hire');expect(html).not.toContain('Send offer');
 expect(talentDetailHtml({...detail,offerDocumentsEditable:true})).not.toContain('until the original HR hire delivery is confirmed');
});

function sourcePresentationActor(modules:string[],permissions:string[]):WorkContext{
 return {...sourceActor,modules,role:'custom',iam:{roleRevision:1,identityVersion:1,permissions,grantablePermissions:[],principalId:'local:'+sourceActor.userId,personId:null,freshUntil:null}};
}

// Accepted-hire preparation stays on the original source without opening Payroll.
import {HirePayGroupSetup} from '@erpx/talent-ui/components/hire-pay-group-setup';
import {createHirePayGroupCommands,type HirePayGroupSource} from '@erpx/talent-ui/lib/hire-pay-group-command';
import {hireHandoffPayGroupSchema,type HireHandoffPayGroupInput} from '@erpx/people-payroll-server/domain/hire-handoff-pay-group';
import {setContextSwitching} from '@erpx/work-projection-ui/lib/context-switch';
import {officeApiAllowed} from '@erpx/platform-runtime-ui/lib/product-api-policy';
const hireGroupSource:HirePayGroupSource={base:'/holdings/holding',companyId:'company',handoffId:'actual-handoff',offerVersion:4,candidateVersion:1,currency:'THB'},hireGroupInput:HireHandoffPayGroupInput={expectedOfferVersion:4,expectedCandidateVersion:1,input:{name:'Accepted Company monthly group',countryCode:'TH',currency:'THB',frequency:'monthly',timezone:'Asia/Bangkok',overtimeMultiplierBps:15000,prorationMethod:'calendar_days'}};
const hireGroupView=()=>({...handoffSource,companyId:'company',canCreatePayGroup:false,payGroups:[{id:'paygrp-native',name:hireGroupInput.input.name,currency:'THB',frequency:'monthly'}]});
function hireGroupBrowser(){const node={isConnected:true,dataset:{workUser:'hr',workCompany:'company',workAssignment:'hr-assignment',workRevision:'1',workStale:'false'}},browser=Object.assign(new EventTarget(),{location:{origin:'https://recruit.example.test'}}),events:Event[]=[];for(const name of ['erpx:record-command-saved','erpx:work-changed'])browser.addEventListener(name,event=>events.push(event));vi.stubGlobal('window',browser);vi.stubGlobal('document',{documentElement:{dataset:{}},activeElement:null,querySelector:(selector:string)=>selector==='[data-work-revision]'?node:null});setContextSwitching(false);return{node,events};}
it('Recruitment empty-group intake offers only the source-authorized right-drawer trigger without a mount request',()=>{try{const network=vi.fn();vi.stubGlobal('fetch',network);const props={base:hireGroupSource.base,data:{...handoffSource,companyId:'company',payGroups:[],canCreatePayGroup:true as const}},html=renderToStaticMarkup(createElement(HireHandoffEditor,props));expect(html).toContain('Prepare this accepted hire');expect(html).not.toContain('Consume accepted hire');expect(html).not.toContain('name="overtimePercent"');expect(html).not.toContain('/people/payroll');expect(network).not.toHaveBeenCalled();expect(renderToStaticMarkup(createElement(HirePayGroupSetup,{source:hireGroupSource,allowed:false}))).toBe('');}finally{vi.unstubAllGlobals();}});
it.each(['post','refresh'] as const)('Recruitment pay-group %s original JSON retains source/body/key and first completion through late context change',async phase=>{
 const b=hireGroupBrowser();let live:HirePayGroupSource|null={...hireGroupSource},started!:()=>void,release!:()=>void,first=true,edit='original';const ready=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;}),form={isConnected:true,getAttribute:()=>edit} as unknown as HTMLFormElement;class OriginalJSON extends Response{override async json(){started();await pause;return super.json();}}
 const network=vi.fn<(url:RequestInfo|URL,init?:RequestInit)=>Promise<Response>>(async(_url,init)=>{const post=init?.method==='POST',data=post?{id:'paygrp-native',handoffId:'actual-handoff',status:'active',currency:'THB'}:hireGroupView();if(first&&post===(phase==='post')){first=false;return new OriginalJSON(JSON.stringify({data}));}return Response.json({data});});vi.stubGlobal('fetch',network);const commands=createHirePayGroupCommands(()=>live);
 try{const saving=commands.submit(hireGroupInput,{form,formEditVersion:'original'});await ready;if(phase==='post')b.node.dataset.workRevision='2';else live={...hireGroupSource,companyId:'other'};release();await expect(saving).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(commands.pending()).toBe(true);expect(b.events).toEqual([]);b.node.dataset.workRevision='1';live={...hireGroupSource};edit='newer';const outcome=await commands.retry();expect(outcome.unchanged()).toBe(false);expect(outcome.acknowledge()).toBe(true);expect(outcome.acknowledge()).toBe(false);expect((b.events[0] as CustomEvent).detail).toMatchObject({form,formEditVersion:'original'});const posts=network.mock.calls.filter(([,init])=>init?.method==='POST');expect(new Set(posts.map(([,init])=>init?.body)).size).toBe(1);expect(new Set(posts.map(([,init])=>new Headers(init?.headers).get('Idempotency-Key'))).size).toBe(1);}finally{release();vi.unstubAllGlobals();}
});
it('Recruitment pay-group receipt rejects another handoff and keeps unknown outcomes through later authority refusal',async()=>{const b=hireGroupBrowser();let calls=0;const network=vi.fn<(url:RequestInfo|URL,init?:RequestInit)=>Promise<Response>>(async(_url,init)=>{if(init?.method!=='POST')return Response.json({data:hireGroupView()});calls++;if(calls===1)return Response.json({data:{id:'paygrp-native',handoffId:'other',status:'active',currency:'THB'}});if(calls===2)return Response.json({error:{code:'QUEUED_AUTHORITY_CHANGED',message:'Original HR role changed'}},{status:403});return Response.json({data:{id:'paygrp-native',handoffId:'actual-handoff',status:'active',currency:'THB'}});});vi.stubGlobal('fetch',network);const commands=createHirePayGroupCommands(()=>hireGroupSource);try{await expect(commands.submit(hireGroupInput)).rejects.toThrow('acknowledgement is incomplete');await expect(commands.retry()).rejects.toThrow('Original HR role changed');expect(commands.pending()).toBe(true);expect(b.events).toEqual([]);expect(()=>commands.submit({...hireGroupInput,input:{...hireGroupInput.input,name:'Newer draft'}})).toThrow('Resolve the original');expect((await commands.retry()).acknowledge()).toBe(true);const posts=network.mock.calls.filter(([,init])=>init?.method==='POST');expect(new Set(posts.map(([,init])=>new Headers(init?.headers).get('Idempotency-Key'))).size).toBe(1);}finally{vi.unstubAllGlobals();}});
it('Recruitment pay-group actual form keeps newer values and only refreshes its parent after the native receipt and follow-up source complete',async()=>{
 const {readFile}=await import('node:fs/promises'),ts=await import('typescript'),text=await readFile(new URL("../../../modules/talent/ui/src/components/hire-pay-group-setup.tsx",import.meta.url),'utf8'),tree=ts.createSourceFile('actual-hire-group.tsx',text,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),parts:import('typescript').FunctionDeclaration[]=[];const visit=(node:import('typescript').Node)=>{if(ts.isFunctionDeclaration(node)&&node.name?.text==='submit')parts.push(node);ts.forEachChild(node,visit);};visit(tree);expect(parts).toHaveLength(1);const code=ts.transpileModule(parts[0].getText(tree),{compilerOptions:{esModuleInterop: false, target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText,b=hireGroupBrowser(),commands={current:createHirePayGroupCommands(()=>hireGroupSource)},state:Record<string,unknown[]>={},set=(name:string)=>(value:unknown)=>{(state[name]??=[]).push(value);},revision={current:0},onChanged=vi.fn();let edit='original',started!:()=>void,release!:()=>void;const form={isConnected:true,getAttribute:()=>edit,reset:vi.fn()} as unknown as HTMLFormElement,ready=new Promise<void>(resolve=>{started=resolve;}),pause=new Promise<void>(resolve=>{release=resolve;});class OriginalJSON extends Response{override async json(){started();await pause;return super.json();}}class ActualFormData extends FormData{constructor(value:unknown){super();expect(value).toBe(form);for(const [name,field] of Object.entries({name:hireGroupInput.input.name,countryCode:'TH',frequency:'monthly',timezone:'Asia/Bangkok',overtimePercent:'150',prorationMethod:'calendar_days'}))this.set(name,field);}}
 vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>init?.method==='POST'?new OriginalJSON(JSON.stringify({data:{id:'paygrp-native',handoffId:'actual-handoff',status:'active',currency:'THB'}})):Response.json({data:hireGroupView()}));const ports={busyRef:{current:false},setBusy:set('busy'),setError:set('error'),setNotice:set('notice'),revision,allowed:true,disabled:false,changed:false,FormData:ActualFormData,effectiveSeed:hireGroupSource,commands,setUncertain:set('uncertain'),setDirty:set('dirty'),setOpen:set('open'),onChanged},submit=new Function(...Object.keys(ports),`${code}\nreturn submit;`)(...Object.values(ports)) as (form:HTMLFormElement,retry?:boolean)=>Promise<void>;
 try{const saving=submit(form);await ready;expect(onChanged).not.toHaveBeenCalled();expect(b.events).toEqual([]);edit='newer';revision.current++;release();await saving;expect(form.reset).not.toHaveBeenCalled();expect(state.dirty).toBeUndefined();expect(state.open).toBeUndefined();expect(state.notice.at(-1)).toContain('newer form values are retained');expect(onChanged).toHaveBeenCalledOnce();expect(commands.current.pending()).toBe(false);}finally{release();vi.unstubAllGlobals();}
});
it('Recruitment pay-group transport is native-owned exact source-only, strict body/key and server actor with private responses',async()=>{
 const {existsSync}=await import('node:fs'),{readFile}=await import('node:fs/promises'),url='https://recruit.example.test/api/v1/holdings/holding/people/hire-handoffs/actual-handoff/pay-groups';
 for(const p of ['../../../platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/hire-handoffs/[id]/pay-groups/route.ts','../../../apps/recruit/src/app/api/v1/holdings/[holdingSlug]/people/hire-handoffs/[id]/pay-groups/route.ts','../../../apps/people/src/app/api/v1/holdings/[holdingSlug]/people/hire-handoffs/[id]/pay-groups/route.ts'])expect(existsSync(new URL(p,import.meta.url)),p).toBe(false);
 const domain=await readFile(new URL('../../../modules/people-payroll/server/src/domain/native_r3_hire_pay_groups.rs',import.meta.url),'utf8'),http=await readFile(new URL('../../../modules/people-payroll/server/src/adapters/native_r3_hire_pay_groups.rs',import.meta.url),'utf8'),mount=await readFile(new URL('../../../platform/composition/src/native_lane_mounts.rs',import.meta.url),'utf8'),pda=await readFile(new URL('../../../platform/composition/src/private_development_api.rs',import.meta.url),'utf8');
 expect(domain).toContain('pub const PATH: &str = "/api/v1/holdings/{holding_slug}/people/hire-handoffs/{id}/pay-groups"');
 for(const code of ['ORIGIN_FORBIDDEN','COMMAND_KEY_REQUIRED','PERMISSION_REQUIRED'])expect(domain).toContain('"'+code+'"');
 expect(http).toContain('valid_hire_pay_group');expect(http).toContain('"people.manage"');expect(http).toContain('payroll.prepare');expect(http).toContain('private, no-store');expect(http).toContain('"VALIDATION_FAILED"');
 expect(mount).toContain('native_r3_hire_pay_groups::router(');expect(mount).toContain('HirePayGroupsPorts::with_production_pg(');expect(pda).toContain('hire_pay_groups_post');
 const pins=(JSON.parse(await readFile(new URL('../../../scripts/local/native-api-paths.json',import.meta.url),'utf8')) as {holdingPaths:{method:string;path:string}[]}).holdingPaths.filter(entry=>entry.path==='hire-handoffs/{id}/pay-groups');
 expect(pins).toEqual([{method:'GET',path:'hire-handoffs/{id}/pay-groups'},{method:'POST',path:'hire-handoffs/{id}/pay-groups'}]);
 expect(hireHandoffPayGroupSchema.safeParse(hireGroupInput).success).toBe(true);expect(hireHandoffPayGroupSchema.safeParse({...hireGroupInput,companyId:'forged'}).success).toBe(false);expect(hireHandoffPayGroupSchema.safeParse({...hireGroupInput,input:{...hireGroupInput.input,extra:'forged'}}).success).toBe(false);expect(hireHandoffPayGroupSchema.safeParse({...hireGroupInput,expectedOfferVersion:0}).success).toBe(false);
 for(const method of ['GET','HEAD','POST'])expect(officeApiAllowed('recruit',new URL(url).pathname,method)).toBe(true);for(const path of ['/people/pay-groups','/people/hire-handoffs/actual-handoff/pay-groups/extra','/people/hire-handoffs/actual-handoff/schedule'])expect(officeApiAllowed('recruit','/api/v1/holdings/holding'+path,'POST')).toBe(false);expect(officeApiAllowed('apps',new URL(url).pathname,'POST')).toBe(false);
});

import {test,afterEach} from 'vitest';
import type {ReactElement} from 'react';
afterEach(()=>vi.unstubAllGlobals());


import {ApiError} from '@erpx/platform-runtime-server/public/http';


test('Learning worker startup route retired: TS handlers absent and gateway pins live',async()=>{
 const {existsSync}=await import('node:fs'),{readFile}=await import('node:fs/promises');
 expect(existsSync(new URL("../../../products/learn/ui/src/routes/api/v1/holdings/[holdingSlug]/people/learning-worker-startup/[[...path]]/route.ts",import.meta.url))).toBe(false);
 expect(existsSync(new URL("../../../apps/learn/src/app/api/v1/holdings/[holdingSlug]/people/learning-worker-startup/[[...path]]/route.ts",import.meta.url))).toBe(false);
 const pins=JSON.parse(await readFile(new URL("../../../scripts/local/native-api-paths.json",import.meta.url),'utf8')) as {holdingPaths:{method:string;path:string}[]},have=new Set(pins.holdingPaths.map(x=>x.method+' '+x.path));
 for(const p of ['GET people/learning-worker-startup','POST people/learning-worker-startup','GET people/learning-worker-startup/accounts','POST people/learning-worker-startup/prepare','GET people/learning-worker-startup/people','POST people/learning-worker-startup/{personId}/placement/preview','POST people/learning-worker-startup/{personId}/placement/submit','POST people/learning-worker-startup/{personId}/placements/{caseId}/cancel'])expect(have.has(p),p).toBe(true);
});

import * as LearningReact from 'react';

// Named accepted-hire recovery: actual command and owner presenter through
// controlled HTTP/React ports. This is not native SQL or browser acceptance.
import {createHireConsumptionCommands,type HireConsumptionSource,type HireHandoffOwner} from '@erpx/talent-ui/lib/hire-consumption-command';
import {hireConsumptionSchema,type HireConsumptionInput} from '@erpx/people-payroll-server/public/rules/hire-consumption';
import {hasUnsavedWork as hireHasUnsavedWork,registerUnsavedWork as hireRegisterUnsavedWork,contextIsSwitching as hireContextIsSwitching} from '@erpx/work-projection-ui/lib/context-switch';
import {createRequire as hireRequire} from 'node:module';
import {readFileSync as hireRead} from 'node:fs';
import {resolve as hireResolve} from 'node:path';
const intakeInput:HireConsumptionInput={handoffId:'actual-handoff',expectedOfferVersion:4,expectedCandidateVersion:1,payGroupId:'same-currency-group',countryCode:'TH',evidenceRef:'Reviewed original acceptance and identity evidence'};
function intakeReceipt(key:string,input:HireConsumptionInput=intakeInput){return {id:`hire-consumption-${key}`,handoffId:input.handoffId,personId:input.reconcilePersonId??`person-hire-${key}`,engagementId:`engagement-hire-${key}`,compensationId:`compensation-hire-${key}`,status:'consumed' as const,version:1 as const,reconciled:!!input.reconcilePersonId};}
function intakeBrowser(){
 const b=hireGroupBrowser();Object.assign(window.location,{href:'https://recruit.example.test/holdings/holding/people-organization/people/hire-handoffs/actual-handoff',pathname:'/holdings/holding/people-organization/people/hire-handoffs/actual-handoff',search:'',hash:''});
 let current:HireConsumptionSource|null={base:'/holdings/holding',owner:{userId:'hr',companyId:'company'},data:{...handoffSource,companyId:'company'}},edit='original-edit';
 const values={payGroupId:intakeInput.payGroupId,countryCode:'TH',evidenceRef:intakeInput.evidenceRef},NativeFormData=FormData,form={isConnected:true,getAttribute:()=>edit,setAttribute:(_name:string,value:string)=>{edit=value;},reset:vi.fn(()=>{values.evidenceRef='';})} as unknown as HTMLFormElement;
 class IntakeFields extends NativeFormData{constructor(node?:HTMLFormElement){super();if(node===form)for(const [key,value] of Object.entries(values))this.append(key,value);}}
 vi.stubGlobal('FormData',IntakeFields);
 const commands=createHireConsumptionCommands(()=>current);
 return {...b,commands,form,values,get source(){if(!current)throw Error('The source is unmounted');return current;},bind(value:HireConsumptionSource|null){current=value;},edit(value:string){edit=value;}};
}
function intakeDeferred(){let resolve!:()=>void;const promise=new Promise<void>(done=>{resolve=done;});return {promise,resolve};}
it('accepted-hire keeps an original committed request through a later typed403 and blocks a replacement body before exact-key recovery',async()=>{
 const c=intakeBrowser(),posts:RequestInit[]=[],receipts=new Map<string,ReturnType<typeof intakeReceipt>>();let creations=0;
 vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{posts.push(init!);const key=new Headers(init?.headers).get('Idempotency-Key')!;if(posts.length===1){const result=intakeReceipt(key);receipts.set(key,result);creations++;throw Error('Native intake committed; response lost');}if(posts.length===2)return Response.json({error:{code:'WORK_ROLE_UNAVAILABLE',message:'Current original role is unavailable'}},{status:403});return Response.json({data:receipts.get(key)});});
 await expect(c.commands.submit(intakeInput)).rejects.toThrow('response lost');await expect(c.commands.retry()).rejects.toThrow('original role');expect(c.commands.pending()).toBe(true);expect(()=>c.commands.submit({...intakeInput,evidenceRef:'Newer replacement evidence'})).toThrow('original hire handoff');expect(c.events).toEqual([]);const result=await c.commands.retry();expect(result.acknowledge()).toEqual({newer:false});expect(creations).toBe(1);expect(c.commands.pending()).toBe(false);expect(new Set(posts.map(post=>new Headers(post.headers).get('Idempotency-Key'))).size).toBe(1);expect(posts.map(post=>post.body)).toEqual(Array(3).fill(JSON.stringify(intakeInput)));expect(c.events.map(event=>event.type)).toEqual(['erpx:work-changed']);
});
it.each(['Work','owner','purchase/source','unmount'] as const)('accepted-hire withholds all completion when %s changes during ORIGINAL JSON and retains the original key',async change=>{
 const c=intakeBrowser(),started=intakeDeferred(),release=intakeDeferred(),posts:RequestInit[]=[];let first=true;
 class OriginalHireJSON extends Response{override async json(){started.resolve();await release.promise;return super.json();}}
 vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{posts.push(init!);const result=intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!);if(first){first=false;return new OriginalHireJSON(JSON.stringify({data:result}));}return Response.json({data:result});});
 const original=c.source,saving=c.commands.submit(intakeInput,{form:c.form,formEditVersion:'original-edit'}),failure=expect(saving).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});
 try{await started.promise;if(change==='Work')c.node.dataset.workRevision='2';else if(change==='owner')c.bind({...original,owner:{userId:'another-account',companyId:'company'}});else if(change==='purchase/source')c.bind({...original,data:{...original.data,canConsume:false,purchase:{...handoffSource.purchase,revision:'fresh-history-only',newWork:false,settleExisting:false}}});else c.bind(null);release.resolve();await failure;expect(c.commands.pending()).toBe(true);expect(c.form.reset).not.toHaveBeenCalled();expect(c.events).toEqual([]);
  c.node.dataset.workRevision='1';c.bind(change==='purchase/source'?{...original,data:{...original.data,canConsume:false,receipt:{id:intakeReceipt(new Headers(posts[0].headers).get('Idempotency-Key')!).id,person_id:intakeReceipt(new Headers(posts[0].headers).get('Idempotency-Key')!).personId,engagement_id:intakeReceipt(new Headers(posts[0].headers).get('Idempotency-Key')!).engagementId,compensation_id:intakeReceipt(new Headers(posts[0].headers).get('Idempotency-Key')!).compensationId,source_offer_version:4,source_candidate_version:1,created_at:1},purchase:{...handoffSource.purchase,revision:'native-retained-history',settleExisting:false}}}:original);
  const result=await c.commands.retry();expect(result.acknowledge()).toEqual({newer:false});expect(posts[1].body).toBe(posts[0].body);expect(new Headers(posts[1].headers).get('Idempotency-Key')).toBe(new Headers(posts[0].headers).get('Idempotency-Key'));expect(c.form.reset).toHaveBeenCalledOnce();
 }finally{release.resolve();}
});
it('accepted-hire rejects a new Work revision before retry rather than claiming cross-authority native replay',async()=>{const c=intakeBrowser(),send=vi.fn(async()=>{throw Error('Unknown original');});vi.stubGlobal('fetch',send);await expect(c.commands.submit(intakeInput)).rejects.toThrow('Unknown');c.node.dataset.workRevision='2';await expect(c.commands.retry()).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(send).toHaveBeenCalledOnce();expect(c.commands.pending()).toBe(true);expect(c.events).toEqual([]);});
it.each(['id','handoffId','personId','engagementId','compensationId','reconciled','version'] as const)('accepted-hire requires exact native receipt %s before acknowledging any intake',async field=>{const c=intakeBrowser();vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{const result:Record<string,unknown>=intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!);result[field]=field==='version'?2:field==='reconciled'?true:'foreign-source';return Response.json({data:result});});await expect(c.commands.submit(intakeInput)).rejects.toThrow('every original');expect(c.commands.pending()).toBe(true);expect(c.events).toEqual([]);});
it('accepted-hire protects later fields and records native identity independently so a newer draft cannot duplicate intake',async()=>{
 const c=intakeBrowser();vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>Response.json({data:intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!)}));const result=await c.commands.submit(intakeInput,{form:c.form,formEditVersion:'original-edit'});c.values.evidenceRef='Newer unsent evidence';c.edit('newer-edit');expect(result.acknowledge()).toEqual({newer:true});expect(c.form.reset).not.toHaveBeenCalled();expect(c.events.map(event=>event.type)).toEqual(['erpx:work-changed']);expect(()=>c.commands.submit({...intakeInput,evidenceRef:c.values.evidenceRef})).toThrow('already recorded');expect(result.acknowledge()).toBe(false);
});
it.each([[422,'HIRE_PAY_GROUP_INVALID'],[409,'HIRE_HANDOFF_ALREADY_CONSUMED'],[409,'HIRE_HANDOFF_SOURCE_CHANGED'],[409,'HIRE_HANDOFF_PRIVACY_BLOCKED'],[409,'HIRE_PERSON_CHANGED'],[409,'HIRE_IDENTITY_RECONCILIATION_REQUIRED']] as const)('accepted-hire releases only its first proven native %s/%s rollback for correction, retaining the same code after unknown',async(status,code)=>{
 const c=intakeBrowser(),posts:RequestInit[]=[];vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>{posts.push(init!);return posts.length===1?Response.json({error:{code,message:'Original pre-commit refusal'}},{status}):Response.json({data:intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!,{...intakeInput,evidenceRef:'Corrected reviewed evidence'})});});await expect(c.commands.submit(intakeInput)).rejects.toMatchObject({code});expect(c.commands.pending()).toBe(false);expect(c.events).toEqual([]);expect((await c.commands.submit({...intakeInput,evidenceRef:'Corrected reviewed evidence'})).acknowledge()).toEqual({newer:false});expect(new Headers(posts[1].headers).get('Idempotency-Key')).not.toBe(new Headers(posts[0].headers).get('Idempotency-Key'));
 const original=intakeBrowser();let count=0;vi.stubGlobal('fetch',async()=>{if(++count===1)throw Error('Unknown original');return Response.json({error:{code,message:'Later refusal'}},{status});});await expect(original.commands.submit(intakeInput)).rejects.toThrow('Unknown');await expect(original.commands.retry()).rejects.toMatchObject({code});expect(original.commands.pending()).toBe(true);expect(()=>original.commands.submit({...intakeInput,evidenceRef:'Changed later proof'})).toThrow('original hire handoff');
});
it('accepted-hire validates the unchanged strict native request before sending and refuses unsnapshotted/mismatched current owners',()=>{
 const c=intakeBrowser(),network=vi.fn();vi.stubGlobal('fetch',network);expect(hireConsumptionSchema.safeParse({...intakeInput,companyId:'manufactured'}).success).toBe(false);expect(()=>c.commands.submit({...intakeInput,evidenceRef:'short'})).toThrow();expect(c.commands.pending()).toBe(false);c.bind({...c.source,owner:undefined});expect(()=>c.commands.submit(intakeInput)).toThrow('current Work owner');expect(network).not.toHaveBeenCalled();
});

type HireHookCell={value?:unknown;current?:unknown;deps?:readonly unknown[];cleanup?:()=>void};
function intakeHooks(){
 const cells:HireHookCell[]=[],effects:(()=>void)[]=[],layouts:(()=>void)[]=[];let cursor=0;
 const state=(initial:unknown)=>{const index=cursor++;if(!cells[index])cells[index]={value:typeof initial==='function'?initial():initial};return[cells[index].value,(next:unknown)=>{cells[index].value=typeof next==='function'?next(cells[index].value):next;}];};
 const ref=(initial:unknown)=>{const index=cursor++;return cells[index]??(cells[index]={current:initial});};
 const effect=(queue:(()=>void)[],run:()=>void|(()=>void),deps?:readonly unknown[])=>{const index=cursor++,old=cells[index];if(!old||!deps||!old.deps||deps.length!==old.deps.length||deps.some((part,key)=>!Object.is(part,old.deps?.[key])))queue.push(()=>{old?.cleanup?.();const cleanup=run();cells[index]={deps,cleanup:typeof cleanup==='function'?cleanup:undefined};});};
 return{react:{...LearningReact,useState:state,useRef:ref,useEffect:(run:()=>void|(()=>void),deps?:readonly unknown[])=>effect(effects,run,deps),useLayoutEffect:(run:()=>void|(()=>void),deps?:readonly unknown[])=>effect(layouts,run,deps)},render<T>(read:()=>T){cursor=0;const result=read();while(layouts.length)layouts.shift()!();while(effects.length)effects.shift()!();return result;},close(){for(const cell of cells)cell.cleanup?.();}};
}
function intakeNodes(node:LearningReact.ReactNode,out:LearningReact.ReactElement<Record<string,unknown>>[]=[]){LearningReact.Children.forEach(node,child=>{if(!LearningReact.isValidElement<Record<string,unknown>>(child))return;out.push(child);intakeNodes(child.props.children as LearningReact.ReactNode,out);});return out;}
function mountedIntake(c:ReturnType<typeof intakeBrowser>,network:(url:RequestInfo|URL,init?:RequestInit)=>Promise<Response>){
 const require=hireRequire(import.meta.url),ts=require('typescript') as typeof import('typescript'),root=process.env.ERPX_HIRE_HANDOFF_SOURCE_ROOT??'.',source=hireRead(hireResolve(root,'modules/talent/ui/src/components/hire-handoff-editor.tsx'),'utf8'),compiled=ts.transpileModule(source,{compilerOptions:{esModuleInterop: false, target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.ReactJSX}}).outputText,hooks=intakeHooks(),loaded={exports:{} as Record<string,unknown>},router={refresh:vi.fn()};vi.stubGlobal('fetch',network);
 const ports=(name:string):unknown=>{if(name==='react')return hooks.react;if(name==='react/jsx-runtime')return require(name);if(name.endsWith("@erpx/platform-ui/components/foundation"))return {Button:'Button',Field:'Field',FormLayout:'form',InlineNotice:'Notice',Select:'select',TextArea:'textarea',TextInput:'input'};if(name.endsWith("@erpx/platform-ui/components/draft-form-drawer"))return {DraftFormDrawer:'Drawer'};if(name.endsWith("@erpx/talent-ui/components/hire-pay-group-setup"))return {HirePayGroupSetup:'PayGroupSetup'};if(name.endsWith("@erpx/platform-shared-ui/lib/destination-router"))return {useRouter:()=>router};if(name.endsWith("@erpx/work-projection-ui/lib/context-switch"))return {registerUnsavedWork:hireRegisterUnsavedWork,contextIsSwitching:hireContextIsSwitching};if(name.endsWith("@erpx/talent-ui/lib/hire-consumption-command"))return {createHireConsumptionCommands};if(name.endsWith("@erpx/talent-ui/components/talent-editor"))return {TalentEditor:'Drawer'};if(name.endsWith("@erpx/talent-ui/lib/hire-command"))return {sendTalentHireCommand,validHireReceipt};if(name.endsWith("@erpx/work-projection-ui/lib/work-refresh"))return {announceWorkChange:()=>window.dispatchEvent(new Event('erpx:work-changed'))};if(name.endsWith('/command'))return {createTalentAttempts,talentCommandContext:()=>[c.node.dataset.workUser,c.node.dataset.workRevision,c.node.dataset.workCompany,c.node.dataset.workAssignment].join(':'),talentFormUnchanged};throw Error('Unexpected accepted-hire presenter import '+name);};
 new Function('require','module','exports',compiled)(ports,loaded,loaded.exports);
 const Component=loaded.exports.HireHandoffEditor as (props:{base:string;data:typeof c.source.data;owner?:HireHandoffOwner})=>LearningReact.ReactNode;let props={base:c.source.base,data:c.source.data,owner:c.source.owner};
 return {router,render(){return hooks.render(()=>{const outer=Component(props);if(LearningReact.isValidElement<Record<string,unknown>>(outer)){const ownerComponent=outer.type;if(typeof ownerComponent==='function')return Reflect.apply(ownerComponent,undefined,[outer.props]) as LearningReact.ReactNode;}return outer;});},props(data:typeof c.source.data,owner=props.owner){props={...props,data,owner};},close(){hooks.close();}};
}
it('actual accepted-hire drawer closes and reopens a retained original while authority/history advances, preserving newer fields through same-key recovery',async()=>{
 const c=intakeBrowser(),posts:RequestInit[]=[],known=new Map<string,ReturnType<typeof intakeReceipt>>();let lose=true;
 const mounted=mountedIntake(c,async(_url,init)=>{posts.push(init!);const key=new Headers(init?.headers).get('Idempotency-Key')!,receipt=known.get(key)??intakeReceipt(key);known.set(key,receipt);if(lose){lose=false;throw Error('Native intake committed; original reply lost');}return Response.json({data:receipt});}),nodes=()=>intakeNodes(mounted.render()),button=(label:string)=>nodes().find(node=>node.type==='Button'&&node.props.children===label)!;
 try{expect(hireHasUnsavedWork()).toBe(false);Reflect.apply(button('Consume accepted hire').props.onClick as ()=>void,undefined,[]);const form=nodes().find(node=>node.type==='form')!;const reference=form.props.ref as {current:HTMLFormElement|null};reference.current=c.form;Reflect.apply(form.props.onChangeCapture as (event:unknown)=>void,undefined,[{target:{closest:()=>c.form}}]);nodes();expect(hireHasUnsavedWork()).toBe(true);Reflect.apply(form.props.onSubmit as (event:unknown)=>void,undefined,[{currentTarget:c.form,preventDefault:vi.fn()}]);await vi.waitFor(()=>{expect(button('Retry submitted hire handoff')).toBeDefined();expect(button('Retry submitted hire handoff').props.disabled).toBe(false);});
  c.values.evidenceRef='Newer unsent HR evidence';const changed=nodes().find(node=>node.type==='form')!;Reflect.apply(changed.props.onChangeCapture as (event:unknown)=>void,undefined,[{target:{closest:()=>c.form}}]);Reflect.apply(button('Close and retain draft').props.onClick as ()=>void,undefined,[]);let drawer=nodes().find(node=>node.type==='Drawer')!;expect(drawer.props.open).toBe(false);expect(drawer.props.retainFormContents).toBe(true);expect(drawer.props.discardLabel).toBe('Close and retain original request');
  mounted.props({...c.source.data,canConsume:false,receipt:{id:intakeReceipt(new Headers(posts[0].headers).get('Idempotency-Key')!).id,person_id:intakeReceipt(new Headers(posts[0].headers).get('Idempotency-Key')!).personId,engagement_id:intakeReceipt(new Headers(posts[0].headers).get('Idempotency-Key')!).engagementId,compensation_id:intakeReceipt(new Headers(posts[0].headers).get('Idempotency-Key')!).compensationId,source_offer_version:4,source_candidate_version:1,created_at:1},payGroups:[],people:[],purchase:{...handoffSource.purchase,revision:'fresh-retained-history',settleExisting:false}});expect(button('Retry submitted hire handoff')).toBeDefined();Reflect.apply(button('Open retained hire draft').props.onClick as ()=>void,undefined,[]);drawer=nodes().find(node=>node.type==='Drawer')!;expect(drawer.props.open).toBe(true);expect(c.values.evidenceRef).toBe('Newer unsent HR evidence');expect(button('Create onboarding and draft compensation').props.disabled).toBe(true);
  Reflect.apply(button('Retry submitted hire handoff').props.onClick as ()=>void,undefined,[]);await vi.waitFor(()=>{expect(mounted.router.refresh).toHaveBeenCalledOnce();expect(button('Retry submitted hire handoff')).toBeUndefined();});expect(posts[1].body).toBe(posts[0].body);expect(new Headers(posts[1].headers).get('Idempotency-Key')).toBe(new Headers(posts[0].headers).get('Idempotency-Key'));expect(known.size).toBe(1);expect(c.form.reset).not.toHaveBeenCalled();expect(c.values.evidenceRef).toBe('Newer unsent HR evidence');expect(nodes().some(node=>node.type==='Notice'&&String(node.props.children).includes('newer draft'))).toBe(true);expect(hireHasUnsavedWork()).toBe(true);
 }finally{mounted.close();}
 expect(hireHasUnsavedWork()).toBe(false);
});
it('actual accepted-hire presenter cannot publish/reset/refresh after delayed original JSON changes the current Work owner',async()=>{
 const c=intakeBrowser(),started=intakeDeferred(),release=intakeDeferred();class OriginalJSON extends Response{override async json(){started.resolve();await release.promise;return super.json();}}
 const mounted=mountedIntake(c,async(_url,init)=>new OriginalJSON(JSON.stringify({data:intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!)}))),nodes=()=>intakeNodes(mounted.render());
 try{const open=nodes().find(node=>node.type==='Button'&&node.props.children==='Consume accepted hire')!;Reflect.apply(open.props.onClick as ()=>void,undefined,[]);const form=nodes().find(node=>node.type==='form')!;Reflect.apply(form.props.onSubmit as (event:unknown)=>void,undefined,[{currentTarget:c.form,preventDefault:vi.fn()}]);await started.promise;c.node.dataset.workRevision='2';release.resolve();await vi.waitFor(()=>{expect(nodes().some(node=>node.type==='Button'&&node.props.children==='Retry submitted hire handoff'&&!node.props.disabled)).toBe(true);});expect(c.form.reset).not.toHaveBeenCalled();expect(c.events).toEqual([]);expect(mounted.router.refresh).not.toHaveBeenCalled();expect(hireHasUnsavedWork()).toBe(true);
 }finally{release.resolve();mounted.close();}
});
it('actual accepted-hire Server page binds only the current native public user/Company to its named editor without exposing authority',async()=>{
 sourcePage.hire.mockReset().mockResolvedValue({...handoffSource,companyId:sourceActor.companyId});const tree=await HireHandoffPage({params:Promise.resolve({holdingSlug:'holding',id:'actual-handoff'})}),editor=intakeNodes(tree).find(node=>node.type===HireHandoffEditor)!;expect(editor.props.owner).toEqual({userId:sourceActor.userId,companyId:sourceActor.companyId});expect(Object.keys(editor.props.owner as object).sort()).toEqual(['companyId','userId']);expect(JSON.stringify(editor.props.owner)).not.toContain('private-assignment-marker');
});

it('actual Talent detail handoff uses the same native public owner binding without a general People presenter',async()=>{
 const require=hireRequire(import.meta.url),ts=require('typescript') as typeof import('typescript'),source=hireRead(hireResolve(process.env.ERPX_HIRE_HANDOFF_SOURCE_ROOT??'.',"platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/talent/[id]/screen.tsx"),'utf8'),tree=ts.createSourceFile('actual-talent-detail-handoff.tsx',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),fn=tree.statements.find(node=>ts.isFunctionDeclaration(node)&&node.name?.text==='Page');expect(fn).toBeDefined();
 const reads:unknown[][]=[],ports={createElement,requireWorkContext:async()=>sourceActor,publicScope:()=>sourceActor.scope,workspaceBase:()=>'/holdings/holding',nativeTalentDetailPage:async()=>({...talentDetailSource,handoff:{id:'actual-handoff',source_offer_version:4}}),hireHandoffWorkspace:async(...args:unknown[])=>{reads.push(args);return {...handoffSource,companyId:sourceActor.companyId};},pageError:(error:unknown)=>{throw error;},hasPermission:(_actor:unknown,permission:string)=>permission==='people.manage',canonicalUiHref:(value:string)=>value,TalentConsole:'TalentConsole',RecordDocumentPanel:'Documents',PageContent:'main',Card:'section',Link:'a',HireHandoffEditor},compiled=ts.transpileModule(fn!.getText(tree),{compilerOptions:{esModuleInterop: false, target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.React,jsxFactory:'createElement'}}).outputText,Page=new Function(...Object.keys(ports),`const exports={};${compiled}\nreturn Page;`)(...Object.values(ports)) as (props:{params:Promise<{holdingSlug:string;id:string}>})=>Promise<LearningReact.ReactNode>,result=await Page({params:Promise.resolve({holdingSlug:'holding',id:'actual-application'})}),editor=intakeNodes(result).find(node=>node.type===HireHandoffEditor)!;
 expect(editor.props.owner).toEqual({userId:sourceActor.userId,companyId:sourceActor.companyId});expect(reads).toEqual([[sourceActor,'actual-handoff']]);expect(Object.keys(editor.props.owner as object).sort()).toEqual(['companyId','userId']);expect(intakeNodes(result).some(node=>node.type==='Documents')).toBe(false);
});
it('accepted-hire will not ACK a mutated returned native receipt or contradictory retained owner history',async()=>{
 const c=intakeBrowser();vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>Response.json({data:intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!)}));const result=await c.commands.submit(intakeInput);result.receipt.personId='another-person';expect(()=>result.acknowledge()).toThrow('changed before completion');expect(c.commands.pending()).toBe(true);expect(c.events).toEqual([]);
 const other=intakeBrowser();vi.stubGlobal('fetch',async()=>{throw Error('Original unknown');});await expect(other.commands.submit(intakeInput)).rejects.toThrow('Original unknown');other.bind({...other.source,data:{...other.source.data,receipt:{id:'different-native-command',person_id:'different-person',engagement_id:'different-engagement',compensation_id:'different-compensation',source_offer_version:4,source_candidate_version:1,created_at:1}}});vi.stubGlobal('fetch',async(_url:RequestInfo|URL,init?:RequestInit)=>Response.json({data:intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!)}));await expect(other.commands.retry()).rejects.toThrow('contradicts');expect(other.commands.pending()).toBe(true);
});

// V2: reviewed-at-open versions/choices and caller publication leases. The
// original 128830-byte prefix and every V1 case/assertion above are unchanged.
it.each(['accepted source','reconciled Person'] as const)('actual accepted-hire first submit refuses a changed %s instead of silently adopting its new version',async changed=>{
 const c=intakeBrowser(),person={id:'reviewed-person',legal_name:'Reviewed Company identity',version:3,status:'active',merged_into_id:null};c.bind({...c.source,data:{...c.source.data,people:[person]}});Object.assign(c.values,{reconcilePersonId:person.id});
 const posts:RequestInit[]=[],mounted=mountedIntake(c,async(_url,init)=>{posts.push(init!);return Response.json({data:intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!,JSON.parse(String(init?.body)) as HireConsumptionInput)});}),nodes=()=>intakeNodes(mounted.render()),button=(label:string)=>nodes().find(node=>node.type==='Button'&&node.props.children===label)!;
 try{
  Reflect.apply(button('Consume accepted hire').props.onClick as ()=>void,undefined,[]);let form=nodes().find(node=>node.type==='form')!;(form.props.ref as {current:HTMLFormElement|null}).current=c.form;Reflect.apply(form.props.onChangeCapture as (event:unknown)=>void,undefined,[{target:{closest:()=>c.form}}]);
  const original=c.source.data,next={...original,handoff:{...original.handoff,offerVersion:changed==='accepted source'?5:4,candidateVersion:changed==='accepted source'?2:1},people:[{...person,version:changed==='reconciled Person'?4:3}]};mounted.props(next);form=nodes().find(node=>node.type==='form')!;
  Reflect.apply(form.props.onSubmit as (event:unknown)=>void,undefined,[{currentTarget:c.form,preventDefault:vi.fn()}]);await vi.waitFor(()=>{expect(nodes().some(node=>node.type==='Notice'&&node.props.role==='alert'&&String(node.props.children).includes(changed==='accepted source'?'current accepted hire':'explicitly reconcile'))).toBe(true);});expect(posts).toEqual([]);expect(c.form.reset).not.toHaveBeenCalled();expect(mounted.router.refresh).not.toHaveBeenCalled();expect(c.events).toEqual([]);expect(hireHasUnsavedWork()).toBe(true);
  const drawer=nodes().find(node=>node.type==='Drawer')!;Reflect.apply(drawer.props.onDiscard as ()=>void,undefined,[]);Reflect.apply(button('Consume accepted hire').props.onClick as ()=>void,undefined,[]);c.values.evidenceRef='Freshly reviewed original hire evidence';form=nodes().find(node=>node.type==='form')!;Reflect.apply(form.props.onChangeCapture as (event:unknown)=>void,undefined,[{target:{closest:()=>c.form}}]);Reflect.apply(form.props.onSubmit as (event:unknown)=>void,undefined,[{currentTarget:c.form,preventDefault:vi.fn()}]);await vi.waitFor(()=>expect(mounted.router.refresh).toHaveBeenCalledOnce());expect(posts).toHaveLength(1);expect(JSON.parse(String(posts[0].body))).toMatchObject({expectedOfferVersion:next.handoff.offerVersion,expectedCandidateVersion:next.handoff.candidateVersion,expectedPersonVersion:next.people[0].version,reconcilePersonId:person.id});
 }finally{mounted.close();}
});
it('actual accepted-hire retains the reviewed pay group and reconciliation control after an unknown receipt refresh empties live choices',async()=>{
 const c=intakeBrowser(),person={id:'reviewed-person',legal_name:'Reviewed Company identity',version:3,status:'active',merged_into_id:null};c.bind({...c.source,data:{...c.source.data,people:[person]}});Object.assign(c.values,{reconcilePersonId:person.id});
 const posts:RequestInit[]=[],mounted=mountedIntake(c,async(_url,init)=>{posts.push(init!);const input=JSON.parse(String(init?.body)) as HireConsumptionInput,receipt=intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!,input);if(posts.length===1)throw Error('Original receipt committed; reply lost');return Response.json({data:receipt});}),nodes=()=>intakeNodes(mounted.render()),button=(label:string)=>nodes().find(node=>node.type==='Button'&&node.props.children===label)!;
 try{
  Reflect.apply(button('Consume accepted hire').props.onClick as ()=>void,undefined,[]);let form=nodes().find(node=>node.type==='form')!;(form.props.ref as {current:HTMLFormElement|null}).current=c.form;Reflect.apply(form.props.onChangeCapture as (event:unknown)=>void,undefined,[{target:{closest:()=>c.form}}]);Reflect.apply(form.props.onSubmit as (event:unknown)=>void,undefined,[{currentTarget:c.form,preventDefault:vi.fn()}]);await vi.waitFor(()=>expect(button('Retry submitted hire handoff').props.disabled).toBe(false));
  const first=JSON.parse(String(posts[0].body)) as HireConsumptionInput,receipt=intakeReceipt(new Headers(posts[0].headers).get('Idempotency-Key')!,first);mounted.props({...c.source.data,canConsume:false,payGroups:[],people:[],receipt:{id:receipt.id,person_id:receipt.personId,engagement_id:receipt.engagementId,compensation_id:receipt.compensationId,source_offer_version:4,source_candidate_version:1,created_at:1},purchase:{...handoffSource.purchase,settleExisting:false,revision:'retained-native-consumption'}});
  c.values.evidenceRef='Later unsent reconciliation evidence';form=nodes().find(node=>node.type==='form')!;Reflect.apply(form.props.onChangeCapture as (event:unknown)=>void,undefined,[{target:{closest:()=>c.form}}]);Reflect.apply(button('Close and retain draft').props.onClick as ()=>void,undefined,[]);expect(nodes().find(node=>node.type==='Drawer')!.props.open).toBe(false);Reflect.apply(button('Open retained hire draft').props.onClick as ()=>void,undefined,[]);
  const group=nodes().find(node=>node.type==='select'&&node.props.name==='payGroupId')!,identity=nodes().find(node=>node.type==='select'&&node.props.name==='reconcilePersonId')!;expect(group).toBeDefined();expect(identity).toBeDefined();expect(intakeNodes(group.props.children as LearningReact.ReactNode).map(node=>node.props.value)).toEqual(['same-currency-group']);expect(intakeNodes(identity.props.children as LearningReact.ReactNode).map(node=>node.props.value)).toEqual([person.id]);expect(JSON.stringify(identity.props.children)).toContain('revision');expect(JSON.stringify(identity.props.children)).toContain('3');expect(button('Create onboarding and draft compensation').props.disabled).toBe(true);expect(c.values.evidenceRef).toBe('Later unsent reconciliation evidence');
  Reflect.apply(button('Retry submitted hire handoff').props.onClick as ()=>void,undefined,[]);await vi.waitFor(()=>expect(mounted.router.refresh).toHaveBeenCalledOnce());expect(posts[1].body).toBe(posts[0].body);expect(new Headers(posts[1].headers).get('Idempotency-Key')).toBe(new Headers(posts[0].headers).get('Idempotency-Key'));expect(c.form.reset).not.toHaveBeenCalled();expect(c.values.evidenceRef).toBe('Later unsent reconciliation evidence');expect(nodes().some(node=>node.type==='select'&&node.props.name==='reconcilePersonId')).toBe(true);
 }finally{mounted.close();}
});
it.each(['Work','source'] as const)('actual accepted-hire suppresses stale caller errors during ORIGINAL JSON %s change and resynchronizes same-key recovery on return',async changed=>{
 const c=intakeBrowser(),started=intakeDeferred(),release=intakeDeferred(),posts:RequestInit[]=[];class LateOriginalError extends Response{override async json(){started.resolve();await release.promise;return super.json();}}
 const mounted=mountedIntake(c,async(_url,init)=>{posts.push(init!);if(posts.length===1)return new LateOriginalError(JSON.stringify({error:{code:'WORK_ROLE_UNAVAILABLE',message:'STALE_FAILURE_MUST_NOT_PUBLISH'}}),{status:403});return Response.json({data:intakeReceipt(new Headers(init?.headers).get('Idempotency-Key')!)});}),nodes=()=>intakeNodes(mounted.render()),button=(label:string)=>nodes().find(node=>node.type==='Button'&&node.props.children===label)!;
 try{
  Reflect.apply(button('Consume accepted hire').props.onClick as ()=>void,undefined,[]);const form=nodes().find(node=>node.type==='form')!;Reflect.apply(form.props.onSubmit as (event:unknown)=>void,undefined,[{currentTarget:c.form,preventDefault:vi.fn()}]);await started.promise;
  if(changed==='Work')c.node.dataset.workRevision='2';else{mounted.props({...c.source.data,canConsume:false,purchase:{...handoffSource.purchase,settleExisting:false,revision:'current-owner-source'}});nodes();}
  release.resolve();await vi.waitFor(()=>expect(button('Retry submitted hire handoff').props.disabled).toBe(false));expect(nodes().some(node=>node.type==='Notice'&&node.props.role==='alert')).toBe(false);expect(c.form.reset).not.toHaveBeenCalled();expect(mounted.router.refresh).not.toHaveBeenCalled();expect(c.events).toEqual([]);expect(hireHasUnsavedWork()).toBe(true);
  c.node.dataset.workRevision='1';mounted.props(c.source.data);nodes();window.dispatchEvent(new Event('erpx:work-context-changed'));await vi.waitFor(()=>expect(button('Retry submitted hire handoff').props.disabled).toBe(false));Reflect.apply(button('Retry submitted hire handoff').props.onClick as ()=>void,undefined,[]);await vi.waitFor(()=>expect(mounted.router.refresh).toHaveBeenCalledOnce());expect(posts).toHaveLength(2);expect(posts[1].body).toBe(posts[0].body);expect(new Headers(posts[1].headers).get('Idempotency-Key')).toBe(new Headers(posts[0].headers).get('Idempotency-Key'));expect(button('Retry submitted hire handoff')).toBeUndefined();
 }finally{release.resolve();mounted.close();}
});


// Existing Learning eligibility now reaches the original Benefits owner without
// importing its business catalogue or requiring a general People purchase.
import {learningBenefitContinuation} from '@erpx/learning-server/public/benefit-continuation';
import {productNavigationHref as learningBenefitNavigation} from '@erpx/work-projection-ui/lib/product-navigation';
const learningBenefitPort=vi.hoisted(()=>({read:vi.fn()}));
vi.mock("@erpx/benefits-server/public/purchases",()=>({benefitPurchaseControls:learningBenefitPort.read}));
function learningControls(newWork=true,settleExisting=true){const access={newWork,settleExisting,history:true,revision:'minimal-learning-observation'};return {'learn.courses':access,'learn.assignments':access,'learn.results':access,'learn.certificates':access,'people.learner-reference':access};}
function learningContinuationDetail(){
 const row={...assignment,id:'completed-learning-source',company_id:'company',learner_id:sourceActor.userId,status:'completed'};
 return {...workspace,actorId:sourceActor.userId,assignment:row,assignments:[row],history:[],courses:[],handoff:{id:'eligibility-source',assignment_id:row.id,company_id:'company',person_id:'learner-person',eligibility_code:'safety',source_assignment_version:4},certificate:{...certificate,id:'certificate-source',handoff_id:'eligibility-source',company_id:'company',person_id:'learner-person',assignment_id:row.id,source_assignment_version:4,revocation_id:null},purchases:learningControls(false,true)};
}
it('Learning-only source and a role without original read authority never enter the Benefits owner',async()=>{
 learningBenefitPort.read.mockReset();const source=learningContinuationDetail();
 expect(await learningBenefitContinuation(sourcePresentationActor(['learning'],['records.read']),source)).toBeNull();
 expect(await learningBenefitContinuation(sourcePresentationActor(['learning','benefits'],[]),source)).toBeNull();
 expect(learningBenefitPort.read).not.toHaveBeenCalled();
});
it('Learning continuation requires the exact current learner, Company, assignment and immutable certificate handoff before any Benefits read',async()=>{
 learningBenefitPort.read.mockReset();const current=sourcePresentationActor(['learning','benefits'],['records.read']),source=learningContinuationDetail();
 for(const changed of [
  {...source,assignment:{...source.assignment,learner_id:'another-learner'}},
  {...source,certificate:{...source.certificate,company_id:'another-company'}},
  {...source,certificate:{...source.certificate,assignment_id:'another-assignment'}},
  {...source,handoff:{...source.handoff,person_id:'another-person'}},
  {...source,handoff:{...source.handoff,source_assignment_version:3}},
  {...source,assignment:{...source.assignment,version:5}},
  {...source,certificate:null},
  {...source,purchases:{...source.purchases,'learn.certificates':{newWork:false,settleExisting:false,history:false,revision:'absent'}}},
 ])expect(await learningBenefitContinuation(current,changed)).toBeNull();
 expect(learningBenefitPort.read).not.toHaveBeenCalled();
});
it('Learning continuation keeps native Benefits history denial honest and never swallows a failed owner reader',async()=>{
 const current=sourcePresentationActor(['learning','benefits'],['records.read']),source=learningContinuationDetail();learningBenefitPort.read.mockReset();learningBenefitPort.read.mockResolvedValue({newWork:false,settleExisting:false,history:false,revision:'no-history'});expect(await learningBenefitContinuation(current,source)).toBeNull();
 for(const status of [403,404]){learningBenefitPort.read.mockRejectedValueOnce(new ApiError(status,'PACKAGE_REQUIRED','Benefits is unavailable.'));expect(await learningBenefitContinuation(current,source)).toBeNull();}
 const unavailable=new ApiError(503,'NATIVE_READER_UNAVAILABLE','Current source cannot be read.');learningBenefitPort.read.mockRejectedValueOnce(unavailable);await expect(learningBenefitContinuation(current,source)).rejects.toBe(unavailable);
 learningBenefitPort.read.mockResolvedValueOnce(undefined);expect(await learningBenefitContinuation(current,source)).toEqual({eligibilityCode:'safety'});
});
it('Learning continuation uses the existing Company-bound People SSO handoff instead of a local Benefits API or automatic role selection',()=>{
 productSourceEnvironment();try{
  const target=learningBenefitNavigation('/holdings/holding/people-organization/benefits/enrollments',{audience:'learn',companyId:'company',workspaceBase:'/holdings/holding'}),url=new URL(target.href);expect(target.handoff).toBe(true);expect(url.origin).toBe('https://people-dev-erpx.jesadakorn.com');expect(url.pathname).toBe('/sso/start');
  const launch=new URL(url.searchParams.get('next')!,'https://people-dev-erpx.jesadakorn.com');expect(launch.pathname).toBe('/launch');expect(launch.searchParams.get('companyId')).toBe('company');expect(launch.searchParams.get('next')).toBe('/holdings/holding/people-organization/benefits/enrollments');expect([...launch.searchParams.keys()].sort()).toEqual(['companyId','next']);
 }finally{vi.unstubAllEnvs();}
});
