import { afterEach,beforeAll,beforeEach,expect,it,vi } from "vitest";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { env,applyMigrations } from "../../support/runtime-env";
import { expenseFixture,expenseDb as db,key } from "../../support/helpers/expense-fixture";
import {appointmentOverview,departmentRoute,peopleRequestRoute} from '@erpx/organization-server/public/department-authority-reads';
import {changeAppointment,publishDepartmentFlow} from '@erpx/organization-server/public/department-authority';
import {departmentFlowInput} from '@erpx/organization-server/domain/department-authority';
import {approvalView,openApproval} from '@erpx/workflow-server/public/approval-planning';
import {getExpense} from '@erpx/people-payroll-server/public/expense-read';
import { loadIamAuthority } from "@erpx/identity-access-server/public/iam-store";
import { decideDepartmentOverride,departmentOverrideDetail,departmentOverrideWork } from "@erpx/organization-server/public/department-decisions";
import {seedEmployeeRequestRow,applyEmployeeRequestFixture} from '../../support/helpers/engineering-service-hospitality-attachment-owners';
import { recordsPresentationQueries } from "@erpx/records-server/public/presentation-queries";
/** OC738 successor for the deleted employee-requests-read adapter:
 * recordsPresentationQueries owns getEmployeeRequest/employeeRequestDetail
 * over the native detail transport. The legacy (db, actor, id) call
 * signature is preserved; db is unused (native owner reads by actor). */
const getEmployeeRequest = async (_db: unknown, actor: WorkContext, id: string) => (await recordsPresentationQueries(actor.holdingId)).getEmployeeRequest(actor, id, null);
import { flowSettingsHub } from "@erpx/work-projection-server/public/flow-settings-hub";
import { departmentFlowSettingsHistory } from "@erpx/organization-server/public/flow-settings-facts";
import { activeLeavePolicySettings } from "@erpx/people-payroll-server/public/flow-settings-facts";
import { serviceCoverageSettingsHistory } from "@erpx/support-server/public/flow-settings-facts";
import { spendingSettingsHistory } from "@erpx/workflow-server/public/flow-settings-facts";

vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:db,files:env.H001_FILES}),runtimeEnv:async()=>env}));
let f:Awaited<ReturnType<typeof expenseFixture>>;
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);});
beforeEach(async()=>{f=await expenseFixture();});
afterEach(()=>{vi.unstubAllGlobals();vi.unstubAllEnvs();});
/** The native client needs session authority headers; the fixture actor only carries the work scope. */
function nativeOwner():WorkContext{return {...f.owner,authority:{sessionId:'session-1',revision:1,assignmentVersion:1},iam:{permissions:[]}} as unknown as WorkContext;}
/** Serve the native action route in-process with seeded settling effects. */
function stubNativeAction(id:string){
  vi.stubEnv('ERPX_NATIVE_RECORDS_CONFIG',JSON.stringify({privateBaseUrl:'http://127.0.0.1:45993',timeoutMs:1000,holdings:[{origin:'https://test.jesadakorn.com',holdingSlug:'test',holdingId:'h001',companyId:f.company}]}));
  const calls:{url:URL;init:RequestInit}[]=[];
  vi.stubGlobal('fetch',vi.fn(async(url:URL,init:RequestInit)=>{
    calls.push({url,init});
    const body=JSON.parse(String(init.body)) as {action:string;expectedVersion:number;note:string;override:boolean};
    const receipt=await applyEmployeeRequestFixture(db,id,{actorId:f.owner.userId,action:body.action,note:body.note,override:body.override,patch:body.action==="approve"?{state:"awaiting_approval"}:undefined});
    return new Response(JSON.stringify({data:receipt,context:{}}),{status:200,headers:{'content-type':'application/json'}});
  }));
  return calls;
}

it("projects Flow settings through scoped owner queries without broadening visible policy history",async()=>{
  await publishDepartmentFlow(db,f.head,{departmentId:f.department,expectedVersion:0,steps:[{kind:"person",personId:`person-${f.tie.userId}`}],reason:"Visible department policy"},key());
  const view=await flowSettingsHub(f.head,"history");
  expect(view.policyHistory).toEqual(await departmentFlowSettingsHistory(db,f.company,view.authority.departments.map(department=>department.id)));
  expect(view.policyHistory.map(policy=>policy.department_id)).toEqual([f.department]);
  expect(view.canPublish).toBe(true);
  expect(view.configurationHistory).toEqual([]);
  expect(view.serviceOptions).toBeNull();
  expect(view.leavePolicies).toEqual([]);
  expect(await departmentFlowSettingsHistory(db,`unavailable-${f.company}`,[f.department])).toEqual([]);
  expect(await activeLeavePolicySettings(db,`unavailable-${f.company}`)).toEqual([]);
  expect(await serviceCoverageSettingsHistory(db,`unavailable-${f.company}`)).toEqual([]);
  expect(await spendingSettingsHistory(db,`unavailable-${f.company}`)).toEqual([]);
  expect(await spendingSettingsHistory(db,f.company)).toEqual((await db.prepare("SELECT 'Company spending rules' title,record_version version,actor_id actor,created_at at,'Spending rules revision' kind FROM audit_events WHERE action='spending.template.save' AND record_id=? AND authority_json::jsonb->>'companyId'=? ORDER BY created_at DESC").bind(f.company,f.company).all()).results);
});

it("accepts 1–20 ordered selectors and rejects an empty or 21-step flow",()=>{
  const base={departmentId:"department",expectedVersion:0,reason:"Publish ordered approval"};
  const selectors=Array.from({length:21},(_,index)=>({kind:"person" as const,personId:`person-${index}`}));
  expect(departmentFlowInput.safeParse({...base,steps:selectors.slice(0,1)}).success).toBe(true);
  expect(departmentFlowInput.safeParse({...base,steps:selectors.slice(0,20)}).success).toBe(true);
  expect(departmentFlowInput.safeParse({...base,steps:[]}).success).toBe(false);
  expect(departmentFlowInput.safeParse({...base,steps:selectors}).success).toBe(false);
});

it("records explicit HR and head appointments with authority, versions and replay",async()=>{
  const hr={kind:"hr" as const,departmentId:null,positionId:null,personId:`person-${f.tie.userId}`,expectedVersion:0,reason:"Appoint HR lead"};
  const command=key(),first=await changeAppointment(db,f.owner,hr,command);
  expect(await changeAppointment(db,f.owner,hr,command)).toEqual(first);
  await expect(changeAppointment(db,f.owner,{...hr,personId:`person-${f.head.userId}`},command)).rejects.toMatchObject({code:"IDEMPOTENCY_CONFLICT"});
  await expect(changeAppointment(db,f.claimant,{...hr,expectedVersion:1},key())).rejects.toMatchObject({status:403});
  const head={kind:"head" as const,departmentId:f.department,positionId:null,personId:`person-${f.tie.userId}`,expectedVersion:1,reason:"Rotate department head"};
  expect((await changeAppointment(db,f.tie,head,key()) as {version:number}).version).toBe(2);
  await expect(changeAppointment(db,f.tie,head,key())).rejects.toMatchObject({code:"VERSION_CONFLICT"});
  const overview=await appointmentOverview(db,f.owner);
  expect(overview.history.filter((h)=>h.provenance==="explicit")).toHaveLength(2);
  expect((await departmentRoute(db,f.company,f.claimant.userId)).steps[0].userId).toBe(f.tie.userId);
});

it("loads publish authority with a bounded number of database reads",async()=>{
  const prepare=vi.spyOn(db,"prepare");
  try{
    const overview=await appointmentOverview(db,f.owner);
    expect(overview.departments.length).toBeGreaterThan(1);
    const actorLookups=prepare.mock.calls.filter(([sql])=>
      sql.includes("SELECT id FROM hr_people WHERE company_id=? AND iam_same_person"));
    expect(actorLookups).toHaveLength(1);
  }finally{prepare.mockRestore();}
  expect((await appointmentOverview(db,f.head)).canPublishDepartmentIds).toContain(f.department);
});

it("grants People and Leave work from the current HR appointment without granting IAM or Finance",async()=>{
  const unappointed=await f.member("Unappointed HR","hr_admin");
  expect((await loadIamAuthority(db,f.company,unappointed.userId,"hr_admin")).permissions).not.toContain("people.manage");
  const personId=`person-${f.claimant.userId}`;
  await changeAppointment(db,f.owner,{kind:"hr",departmentId:null,positionId:null,personId,expectedVersion:0,reason:"Appoint People lead"},key());
  const appointed=await loadIamAuthority(db,f.company,f.claimant.userId,"employee");
  expect(appointed.permissions).toEqual(expect.arrayContaining(["people.read","people.manage","leave.policy.manage"]));
  expect(appointed.permissions).not.toContain("iam.manage");
  expect(appointed.permissions).not.toContain("finance.pay");
  await db.prepare("UPDATE hr_engagements SET status='ended' WHERE person_id=?").bind(personId).run();
  const departed=await loadIamAuthority(db,f.company,f.claimant.userId,"employee");
  expect(departed.permissions).not.toContain("people.manage");
  expect(departed.hrAppointmentVersion).toBeUndefined();
});

it("freezes the published policy and selected people on submission while new requests use the new version",async()=>{
  await publishDepartmentFlow(db,f.head,{departmentId:f.department,expectedVersion:0,steps:[{kind:"person",personId:`person-${f.head.userId}`},{kind:"position",positionId:(await db.prepare("SELECT position_id FROM hr_engagements WHERE person_id=?").bind(`person-${f.owner.userId}`).first<{position_id:string}>())!.position_id}],reason:"Two department approvals"},key());
  const id=await f.claim();await f.attach(id);await f.action(f.claimant,id,"submit");
  const saved=await approvalView(db,"expense",id,f.head);
  expect(saved.steps.filter(s=>s.stage==="department_approval")).toHaveLength(2);
  expect(JSON.parse(saved.steps[0].route_snapshot_json!)).toMatchObject({departmentPolicyVersion:1,selectedPersonId:`person-${f.head.userId}`});
  await publishDepartmentFlow(db,f.head,{departmentId:f.department,expectedVersion:1,steps:[{kind:"person",personId:`person-${f.tie.userId}`}],reason:"New flow for new requests"},key());
  expect((await approvalView(db,"expense",id,f.head)).steps[0].approver_user_id).toBe(f.head.userId);
  expect((await departmentRoute(db,f.company,f.claimant.userId)).steps[0].userId).toBe(f.tie.userId);
  await f.action(f.head,id,"approve");
  expect((await getExpense(f.owner,id)).workflow_stage).toBe("department_approval");
  expect((await approvalView(db,"expense",id,f.owner)).currentApprover?.approver_user_id).toBe(f.owner.userId);
});

it("lets only a higher real reporting manager override a pending department step with a reason",async()=>{
  const id=await f.claim();await f.attach(id);await f.action(f.claimant,id,"submit");
  expect((await approvalView(db,"expense",id,f.owner)).canOverride).toBe(true);
  expect((await approvalView(db,"expense",id,f.tie)).canOverride).toBe(false);
  expect((await departmentOverrideWork(f.owner)).find(item=>item.id===id)).toMatchObject({queue:"todo",actionKind:"override",relationships:["approval"]});
  expect(Object.keys(await departmentOverrideDetail(f.owner,"expense",id))).not.toContain("amount");
  const row=await getExpense(f.owner,id);
  const command=key(),input={kind:"expense",id,expectedVersion:Number(row.version),outcome:"approve",reason:"Manager is unavailable; reviewed the receipt"};
  const decided=await decideDepartmentOverride(f.owner,input,command);
  expect(await decideDepartmentOverride(f.owner,input,command)).toEqual(decided);
  const view=await approvalView(db,"expense",id,f.owner),event=view.history.find(h=>h.action==="override");
  expect(event).toMatchObject({previous_approver_user_id:f.head.userId,approver_user_id:f.owner.userId,actor_user_id:f.owner.userId});
  expect(JSON.parse(event!.authority_json!)).toMatchObject({outcome:"approve",originalApproverUserId:f.head.userId});
  expect(view.currentApprover?.stage).toBe("accounts_review");
});

it("keeps non-request department overrides on the retained TypeScript decisions",async()=>{
  // No native Records config is installed here: an accidental native call would fail closed.
  vi.stubEnv('ERPX_NATIVE_RECORDS_CONFIG',undefined);
  const id=await f.claim();await f.attach(id);await f.action(f.claimant,id,"submit");
  const row=await getExpense(f.owner,id);
  const decided=await decideDepartmentOverride(f.owner,{kind:"expense",id,expectedVersion:Number(row.version),outcome:"approve",reason:"Manager is unavailable; reviewed the receipt"},key());
  expect(decided).toMatchObject({id});
});

it("overrides only the pending purchase department step and continues to Accounting",async()=>{
  const command=key(),id=`request-${command}`;
  await seedEmployeeRequestRow(db,id,{companyId:f.company,kind:"purchase",title:"Replacement laptop",description:"Replace broken laptop",location:"Office",branchId:f.branch,departmentId:f.department,currency:"THB",items:[{description:"Laptop",quantity:"1",estimatedCost:"25000"}],requesterUserId:f.claimant.userId,createdBy:f.claimant.userId});
  await applyEmployeeRequestFixture(db,id,{actorId:f.claimant.userId,action:"submit",note:"Department need",patch:{state:"awaiting_approval",approvalJson:JSON.stringify({pool:[f.head.userId],route:{steps:[{stage:"department_approval",userId:f.head.userId,authority:"department",snapshot:{departmentPolicyVersion:1}},{stage:"accounts_review",userId:f.reviewer.userId,authority:"finance_preparer",snapshot:{spendingPolicy:1}},{stage:"accounts_approval",userId:f.manager.userId,authority:"finance_approver",snapshot:{spendingPolicy:1}}]},currentStep:0,decisions:[],decision:"pending"})}});
  const request={id};
  const before=await getEmployeeRequest(db,f.owner,request.id),commandKey=key();
  const input={kind:"request",id:request.id,expectedVersion:before.version,outcome:"approve",reason:"Head unavailable; reviewed department need"};
  expect((await departmentOverrideWork(f.owner)).some(item=>item.id===request.id)).toBe(true);
  const calls=stubNativeAction(request.id);
  const result=await decideDepartmentOverride(nativeOwner(),input,commandKey,'session=1');
  expect(await decideDepartmentOverride(nativeOwner(),input,commandKey,'session=1')).toEqual(result);
  expect(calls).toHaveLength(2);
  expect(calls[0]!.url.pathname).toBe(`/api/v1/holdings/test/requests/${request.id}/actions`);
  expect(JSON.parse(String(calls[0]!.init.body))).toMatchObject({action:'approve',expectedVersion:before.version,note:input.reason,override:true});
  expect((calls[0]!.init.headers as Record<string,string>)['cookie']).toBe('session=1');
  const after=await getEmployeeRequest(db,f.owner,request.id),saved=JSON.parse(after.approval_json);
  expect(after.state).toBe("awaiting_approval");
  expect(saved.currentStep).toBe(1);
  expect(saved.decisions[0]).toMatchObject({override:true,originalApproverUserId:f.head.userId,actualApproverUserId:f.owner.userId});
});

it("records a rejected equipment override with both identities and prevents a second decision",async()=>{
  const command=key(),id=`request-${command}`;
  await seedEmployeeRequestRow(db,id,{companyId:f.company,kind:"equipment",title:"Replacement device",description:"Existing device is broken",location:"Office",branchId:f.branch,departmentId:f.department,neededDate:"2026-10-01",currency:"THB",items:[{description:"Laptop",quantity:"1",estimatedCost:"25000"}],requesterUserId:f.claimant.userId,createdBy:f.claimant.userId});
  await applyEmployeeRequestFixture(db,id,{actorId:f.claimant.userId,action:"submit",note:"Replacement need",patch:{state:"awaiting_approval",approvalJson:JSON.stringify({pool:[f.head.userId],route:{steps:[{stage:"department_approval",userId:f.head.userId,authority:"department",snapshot:{departmentPolicyVersion:1}}]},currentStep:0,decisions:[],decision:"pending"})}});
  const request={id};
  const before=await getEmployeeRequest(db,f.owner,request.id);
  const calls=stubNativeAction(request.id);
  await decideDepartmentOverride(nativeOwner(),{kind:"request",id:request.id,expectedVersion:before.version,outcome:"reject",reason:"Replacement requires a revised specification"},key());
  expect(JSON.parse(String(calls[0]!.init.body))).toMatchObject({action:'reject',override:true});
  const after=await getEmployeeRequest(db,f.owner,request.id),saved=JSON.parse(after.approval_json);
  expect(after.state).toBe("rejected");
  expect(saved.decisions.at(-1)).toMatchObject({override:true,originalApproverUserId:f.head.userId,actualApproverUserId:f.owner.userId});
  await expect(decideDepartmentOverride(nativeOwner(),{kind:"request",id:request.id,expectedVersion:after.version,outcome:"approve",reason:"Late duplicate"},key())).rejects.toMatchObject({code:"OVERRIDE_UNAVAILABLE"});
  expect(calls).toHaveLength(1);
});


it("opens leave routes for the appointed HR person and rejects a withdrawn appointment snapshot",async()=>{
  const input={kind:"hr" as const,departmentId:null,positionId:null,personId:`person-${f.owner.userId}`,expectedVersion:0,reason:"Independent appointed HR"};
  await changeAppointment(db,f.owner,input,key());
  const route=await peopleRequestRoute(db,f.company,f.claimant.userId);
  expect(route.blockedReason).toBeNull();
  expect(route.steps.at(-1)?.snapshot).toMatchObject({appointmentKind:"hr",appointedPersonId:input.personId});
  const current=await openApproval(db,key(),"leave",key(),"request",f.claimant.userId,null,route,1);
  await db.batch(current.statements);
  const stale=await openApproval(db,key(),"leave",key(),"request",f.claimant.userId,null,route,1);
  await changeAppointment(db,f.owner,{...input,personId:`person-${f.tie.userId}`,expectedVersion:1,reason:"Replace isolated HR reviewer"},key());
  await expect(db.batch(stale.statements)).rejects.toMatchObject({code:"23514"});
});
