import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { applyMigrations, env } from "../../support/runtime-env";
import { expenseFixture, expenseDb as db, key, transitionExpenseNative } from "../../support/helpers/expense-fixture";
import { getWorkReview } from "@erpx/work-projection-server/public/work-review";
import { workReviewCommand } from "@erpx/work-projection-ui/lib/work-review";
import {seedEmployeeRequestRow,applyEmployeeRequestFixture} from '../../support/helpers/engineering-service-hospitality-attachment-owners';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { recordsPresentationQueries } from "@erpx/records-server/public/presentation-queries";
/** OC738 successor for the deleted employee-requests-read adapter:
 * recordsPresentationQueries owns getEmployeeRequest/employeeRequestDetail
 * over the native detail transport. The legacy (db, actor, id) call
 * signature is preserved; db is unused (native owner reads by actor). */
const getEmployeeRequest = async (_db: unknown, actor: WorkContext, id: string) => (await recordsPresentationQueries(actor.holdingId)).getEmployeeRequest(actor, id, null);
import {createLeave,submitLeave,leaveDraftSchema} from '@erpx/people-payroll-server/public/leave';
import * as flowRouting from "@erpx/workflow-server/public/flow-routing";

vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:env.H001_DB,files:env.H001_FILES}),runtimeEnv:async()=>env}));
let f: Awaited<ReturnType<typeof expenseFixture>>;
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);});
beforeEach(async()=>{f=await expenseFixture();});

it("reads the recorded independent expense route and uses an idempotent owner command",async()=>{
  const id=await f.claim();await f.attach(id);await f.action(f.claimant,id,"submit");
  const review=await getWorkReview(f.head,"expense",id);
  expect(review.source).toMatchObject({kind:"expense",id,version:review.version});
  expect(review.requester).toBeTruthy();expect(review.evidence).toHaveLength(1);
  expect(review.permittedActions).toEqual(expect.arrayContaining(["approve","reject"]));
  expect((await getWorkReview(f.claimant,"expense",id)).permittedActions).toEqual([]);
  const command=workReviewCommand("expense",id,review.version,"approve","Reviewed original evidence"), receipt=key();
  const input=command.body;
  await expect(transitionExpenseNative(f.head,id,"approve",{...input,expectedVersion:review.version-1},key())).rejects.toMatchObject({status:409});
  const result=await transitionExpenseNative(f.head,id,"approve",input,receipt);
  expect(await transitionExpenseNative(f.head,id,"approve",input,receipt)).toEqual(result);
  await expect(transitionExpenseNative(f.head,id,"approve",input,key())).rejects.toMatchObject({status:403});
  expect((await getWorkReview(f.head,"expense",id)).permittedActions).toEqual([]);
  expect((await getWorkReview(f.reviewer,"expense",id)).fullReviewReason).toContain("accounting");
});

it("requires a fresh review if the record changes between detail and route reads",async()=>{
  const id=await f.claim();await f.attach(id);await f.action(f.claimant,id,"submit");
  const resolve=flowRouting.resolveFlow;
  const changed=vi.spyOn(flowRouting,"resolveFlow").mockImplementation(async(...args)=>{const result=await resolve(...args);return {...result,recordVersion:result.recordVersion+1};});
  try {await expect(getWorkReview(f.head,"expense",id)).rejects.toMatchObject({status:409,code:"VERSION_CONFLICT"});}
  finally {changed.mockRestore();}
});

it("does not disclose expense evidence across companies or to an unrelated employee",async()=>{
  const id=await f.claim();await f.attach(id);await f.action(f.claimant,id,"submit");
  await expect(getWorkReview({...f.head,companyId:`other-${key()}`},"expense",id)).rejects.toMatchObject({status:404});
  const unrelated=await f.member("unrelated","employee",1,f.department);
  await expect(getWorkReview(unrelated,"expense",id)).rejects.toMatchObject({status:404});
});

it("shows purchase return authority and keeps accounting preparation in the full source",async()=>{
  const command=key(),id=`request-${command}`;
  await seedEmployeeRequestRow(db,id,{companyId:f.company,kind:"purchase",title:"Replace workstation",description:"A replacement for daily work",location:"Office",branchId:f.branch,departmentId:f.department,currency:"THB",items:[{description:"Laptop",quantity:"1",estimatedCost:"100"}],requesterUserId:f.claimant.userId,createdBy:f.claimant.userId});
  await applyEmployeeRequestFixture(db,id,{actorId:f.claimant.userId,action:"submit",note:"Ready for review",patch:{approvalJson:JSON.stringify({pool:[f.head.userId],route:{steps:[{stage:"department_approval",userId:f.head.userId,authority:"department"}]},currentStep:0,decisions:[],decision:"pending"})}});
  const review=await getWorkReview(f.head,"purchase_request",id);
  expect(review.permittedActions).toContain("approve");expect(review.permittedActions).toContain("return");
  expect(review.steps.some(step=>step.person===f.head.userId)).toBe(false);
  await expect(getWorkReview(f.head,"equipment_request",id)).rejects.toMatchObject({status:404});
  await applyEmployeeRequestFixture(db,id,{actorId:f.head.userId,action:"approve",note:"Need confirmed"});
  const row=await getEmployeeRequest(db,f.reviewer,id);
  expect(row.version).toBeGreaterThan(review.version);
  const preparation=await getWorkReview(f.reviewer,"purchase_request",id);
  expect(preparation.permittedActions).toEqual([]);expect(preparation.fullReviewReason).toContain("accounting");
});

it("reads a leave review through the leave owner and preserves its source version",async()=>{
  await f.member("hr-reviewer","hr_admin",10,f.department);
  const saved=await createLeave(f.claimant,{startDate:"2026-10-15",days:1,handoverNote:"Team handover"},key());
  const id=String(saved.id);
  await submitLeave("h001",id,leaveDraftSchema.parse({startDate:"2026-10-15",days:1,handoverNote:"Team handover",expectedVersion:1}),key(),f.claimant);
  const review=await getWorkReview(f.head,"leave",id);
  expect(review.source.href).toContain(`/tasks/people_payroll/${id}`);
  expect(review.source.version).toBe(review.version);
  expect(review.permittedActions).toContain("approve");
});
