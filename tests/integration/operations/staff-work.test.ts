import { env } from "../../support/runtime-env";
import { applyMigrations, type TestMigration } from "../../support/runtime-env";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import {
  activeStaff,
  requestRoute,
} from "@erpx/operations-server/public/staff-policy";
import { setDepartmentHead } from "../../support/operations/staff-settings-fixture";
import {approvalView,prepareDecision,openApproval} from '@erpx/workflow-server/public/approval-planning';
import {rerouteApproval} from '@erpx/workflow-server/public/approvals';
import {projectSchema,taskSchema,taskDetail,listTasks} from '@erpx/operations-server/public/staff-tasks';
import {saveTask} from '../../support/operations/staff-tasks-fixture';
import {taskWorkState} from '@erpx/operations-server/public/staff-task-read';
import {getTask} from '@erpx/operations-server/public/staff-task-read';
import { templateSchema } from "@erpx/operations-server/domain/routines";
import {seedRoutineFor,seedRoutineRunTask,seedRoutineSchedule} from "./routine-fixtures";
import {createLeave,submitLeave,approveLeave,transitionLeave,leaveDraftSchema,leaveDecisionSchema,leaveLifecycleSchema} from '@erpx/people-payroll-server/public/leave';
import {getLeave} from '@erpx/people-payroll-server/public/leave-read';
import {saveExpense,expenseUpdateSchema} from '@erpx/people-payroll-server/public/expenses';
import {getExpense} from '@erpx/people-payroll-server/public/expense-read';
import {commitWorkflowCommand} from "../../support/helpers/native-workflow-commit";
import { administrationAccess } from "@erpx/platform-runtime-server/public/administration";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { attachmentBindingState, enableAttachmentV2ForTest, seedAttachmentSet } from "../../support/helpers/attachment-v2";
import {seedProjectFor} from '../projects/project-actual-fixtures';
import {fixtureNativeContext,fixtureNativeHttp} from '../../support/helpers/expense-fixture';
vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({
  holdingResources: async () => ({ write: env.H001_DB, files: env.H001_FILES }),
  runtimeEnv: async () => env,
}));
// Retained Work snapshot reads consume the native People Payroll owned reader
// after the payroll reader retirement; these routine/task cases seed no payroll.
vi.mock("@erpx/people-payroll-ui/public/native-payroll-summary-owned", () => ({
  ownedPeoplePayrollWorkRows: async () => [],
  ownedPeoplePayrollRun: async (_actor: { holdingSlug: string }, _holdingSlug: string, id: string) => ({ run: { id }, items: [], exports: [], corrections: [], paymentBatch: null, paymentItems: [] }),
}));
const db = env.H001_DB;
const seedAck=(postId:string,userId:string,version:number,commandId:string)=>db.prepare("INSERT INTO social_handover_acknowledgements(post_id,user_id,post_version,acknowledged_at,command_id) VALUES(?,?,?,?,?)").bind(postId,userId,version,Date.now(),commandId).run();
type SeedSource={kind:string,id:string};
const seedPublishedHandover=async(opts:{author:WorkContext,body:string,sources:SeedSource[],recipientIds:string[],commandKey?:string})=>{
 const id=key(),now=Date.now(),commandKey=opts.commandKey??key();
 const sourceBindings=opts.sources.map(source=>({kind:source.kind,id:source.id}));
 const participants=[...new Set([opts.author.userId,...opts.recipientIds])];
 await db.batch([
  db.prepare("INSERT INTO social_posts(id,author_id,author_name,company_id,branch_id,body,audience_kind,purpose,version,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,1,?,?)").bind(id,opts.author.userId,opts.author.name,company,opts.author.branchId??null,opts.body,"participants","handover",now,now),
  ...opts.sources.map((source,index)=>db.prepare("INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id) VALUES(?,?,?,?)").bind(id,index,source.kind,source.id)),
  ...participants.map(userId=>db.prepare("INSERT INTO social_post_participants(post_id,user_id) VALUES(?,?)").bind(id,userId)),
  db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)").bind(commandKey,"work.handover.publish",opts.author.userId,"fixture",id,JSON.stringify({id,sourceBindings}),now,JSON.stringify({companyId:company})),
  db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)").bind(`${commandKey}-operations`,"work.handover.publish",opts.author.userId,"fixture",id,JSON.stringify({id,sourceBindings}),now,JSON.stringify({companyId:company})),
 ]);
 return {id};
};
type SeedInboxEventInput={key:string,companyId:string,sourceType:string,sourceId:string,sourceVersion:number,actorUserId?:string|null,category:string,preview:string,recipientIds:string[],createdAt?:number};
// Direct native seeding with the owner literals pinned in
// modules/collaboration/server/src/adapters/inbox_write.rs
// (INSERT_EVENT_SQL / INSERT_DELIVERY_SQL), replacing the retired TS
// inbox writer calls in this suite.
async function seedInboxEvent(database:typeof db,input:SeedInboxEventInput){
 const now=input.createdAt??Date.now();
 await database.prepare("INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(company_id,event_key) DO NOTHING").bind(key(),input.companyId,input.key,input.sourceType,input.sourceId,input.sourceVersion,input.actorUserId??null,input.category,input.preview,now).run();
 const eventId=await database.prepare("SELECT id FROM inbox_events WHERE company_id=? AND event_key=?").bind(input.companyId,input.key).first<string>("id")??"";
 for(const userId of new Set(input.recipientIds))await database.prepare("INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES(?,?,?,?,?) ON CONFLICT(event_id,user_id) DO NOTHING").bind(key(),eventId,input.companyId,userId,now).run();
}
// Native PDA Inbox state write (gateway pin
// holdings/{slug}/inbox/notifications/{id}/state) via the fixture
// minted session, replacing the retired TS inbox state writer calls
// in this suite. The native route requires Idempotency-Key; the
// withdrawn-source visibility qualification runs in the native owner.
async function changeInboxStateNative(actor:WorkContext,id:string,state:{read?:boolean;archived?:boolean}){
 const cfg=process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG,base=cfg?String((JSON.parse(cfg) as {privateBaseUrl?:unknown}).privateBaseUrl??""):"";
 if(!base)throw Object.assign(new Error("The native Collaboration service is unavailable."),{status:503,code:"NATIVE_COLLABORATION_UNAVAILABLE"});
 const session=await fixtureNativeContext(actor),context={...session.context},authority=(actor as WorkContext&{authority?:{revision?:unknown;assignmentVersion?:unknown}}).authority;
 if(authority){if(typeof authority.revision==="number")context["x-erpx-context-revision"]=String(authority.revision);if(typeof authority.assignmentVersion==="number")context["x-erpx-context-assignment-version"]=String(authority.assignmentVersion);}
 const result:{status:number;json:{data?:unknown;error?:{code?:unknown;message?:unknown}}|null}=await fixtureNativeHttp(session.base,`/api/v1/holdings/${actor.holdingSlug}/inbox/notifications/${encodeURIComponent(id)}/state`,{method:"POST",host:session.host,origin:`https://${session.host}`,cookie:session.cookie,headers:{...context,"idempotency-key":crypto.randomUUID()},body:state});
 if(result.status<200||result.status>=300)throw Object.assign(new Error(String(result.json?.error?.message??"The Collaboration request failed.")),{status:result.status||503,code:String(result.json?.error?.code??"NATIVE_COLLABORATION_FAILED")});
 return result.json?.data as {id:string;readAt:number|null;archivedAt:number|null}|undefined;
}
let company: string,
  branch: string,
  department: string,
  otherDepartment: string;
let requester: WorkContext,
  head: WorkContext,
  hr: WorkContext,
  owner: WorkContext,
  worker: WorkContext,
  outsider: WorkContext;
afterEach(()=>vi.unstubAllEnvs());
const key = () => crypto.randomUUID();
const user = (name: string) => `${company}-${name}`;
function actor(
  name: string,
  role = "employee",
  dept = department,
): WorkContext {
  return {
    userId: user(name),
    assignmentId: `grant-${user(name)}`,
    role,
    companyId: company,
    branchId: branch,
    departmentId: dept,
    holdingId: "h001",
    holdingSlug: "test",
    holdingName: "Test",
    name,
    email: `${name}@example.test`,
    scope: {
      kind: "department",
      holdingId: "h001",
      holdingSlug: "test",
      holdingName: "Test",
      companyId: company,
      branchId: branch,
      departmentId: dept,
      departmentSlug: "test",
      departmentName: "Test",
    },
    assignmentScope: "holding",
    inherited: true,
    modules: [],
    assignments: [],
    workspaces: [],
  };
}
async function staff(
  name: string,
  role = "employee",
  dept = department,
  type = "employee",
) {
  const id = user(name),
    person = `person-${id}`,
    engagement = `eng-${id}`;
  await db.batch([
    db
      .prepare(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES(?,?,?,'[]',?,0,9999999999999,'holding')",
      )
      .bind(`grant-${id}`, id, role, company),
    db
      .prepare(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES(?,?,?,?,'TH','fixture',1,1)",
      )
      .bind(person, id, company, name),
    db
      .prepare(
        "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'active','2020-01-01','Test staff','THB','fixture',1,1)",
      )
      .bind(
        engagement,
        person,
        company,
        branch,
        dept,
        type,
        type === "contractor" ? "contractor" : "salaried",
      ),
  ]);
  return actor(name, role, dept);
}
async function leave() {
  const created = await createLeave(
    requester,
    { startDate: "2026-09-14", days: 2, handoverNote: "Team handover" },
    key(),
  );
  return String(created.id);
}
async function submit(id: string, version = 1) {
  return submitLeave(
    "h001",
    id,
    leaveDraftSchema.parse({
      startDate: "2026-09-14",
      days: 2,
      handoverNote: "Team handover",
      expectedVersion: version,
    }),
    key(),
    requester,
  );
}
async function task(
  start: string[] = [],
  completion: string[] = [head.userId],
  assignee = worker.userId,
) {
  const result = await saveTask(
    db,
    requester,
    null,
    taskSchema.parse({
      title: "Inspect deliveries",
      description: "Check the receiving log",
      assigneeUserId: assignee,
      dueAt: "2026-10-01T02:00:00Z",
      startApprovers: start,
      completionApprovers: completion,
    }),
    key(),
  );
  return String(result.id);
}
/**
 * Seeds a task transition through the owning row. Native `staff_work` owns the
 * command itself; these read-projection and purchase tests only need the state,
 * version and completion note a settled command leaves behind.
 */
const settledState = { submit: "ready", start: "in_progress", complete: "completed", cancel: "cancelled" } as const;
async function action(
  who: WorkContext,
  id: string,
  act: keyof typeof settledState,
  note = "Verified",
) {
  const row = await getTask(db, who, id), now = Date.now(), version = row.version + 1;
  await db.prepare("UPDATE staff_tasks SET state=?,completion_note=CASE WHEN ? IN ('complete','save-progress') THEN ? ELSE completion_note END,blocked_reason=NULL,version=version+1,updated_at=? WHERE id=? AND version=?")
    .bind(settledState[act], act, note, now, id, row.version).run();
  if (act === "complete" || act === "cancel")
    await db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)")
      .bind(`fixture-${key()}`, act === "cancel" ? "task.cancel" : "task.complete", who.userId, "f".repeat(64), id, JSON.stringify({ id, state: settledState[act], version }), now, JSON.stringify({ companyId: who.companyId })).run();
  return { id, state: settledState[act], version };
}

beforeAll(async () => {
  enableAttachmentV2ForTest();
  await applyMigrations(
    db,
    (env as typeof env & { STAFF_TEST_MIGRATIONS: TestMigration[] })
      .STAFF_TEST_MIGRATIONS,
  );
});
beforeEach(async () => {
  company = `co-${key()}`;
  branch = `b-${company}`;
  department = `d-${company}`;
  otherDepartment = `other-${company}`;
  for (const [id, kind, parent, slug] of [
    [company, "company", null, company],
    [branch, "branch", company, branch],
    [department, "department", branch, department],
    [otherDepartment, "department", branch, otherDepartment],
  ])
    await db
      .prepare(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,?,?,?,?,?,?)",
      )
      .bind(
        id,
        kind,
        slug,
        id,
        parent,
        company,
        kind === "department" ? branch : null,
      )
      .run();
  requester = await staff(
    "requester",
    "sales_operator",
    department,
    "contractor",
  );
  head = await staff("head", "people_manager", otherDepartment);
  hr = await staff("hr", "hr_admin", otherDepartment);
  owner = await staff("owner", "holding_owner");
  worker = await staff("worker", "treasury", otherDepartment);
  outsider = await staff("outsider", "people_manager");
  await db.prepare("UPDATE hr_engagements SET manager_person_id=? WHERE person_id=?").bind(`person-${head.userId}`,`person-${requester.userId}`).run();
  await setDepartmentHead(db, company, department, `person-${head.userId}`, 0, owner.userId);
});
describe("Staff request routing and approval transactions", () => {
  it("allows employees and contractors under every business role, and missing levels do not block personal requests", async () => {
    const chart = `chart-${company}`,
      account = `expense-${company}`;
    await db.batch([
      db
        .prepare(
          "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES(?,?,'Staff test chart','THB','fixture',1,1)",
        )
        .bind(chart, company),
      db
        .prepare(
          "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,'5000','Operating expense','expense','THB',1,1)",
        )
        .bind(account, chart, company),
      db
        .prepare(
          "INSERT INTO commerce_settings VALUES(?,?,?, ?,?,?,?,?,?,?,?,?)",
        )
        .bind(company, chart, "THB", ...Array(9).fill(account)),
    ]);
    for (const workerType of ["employee", "contractor"]) {
      for (const role of [
        "holding_owner",
        "sales_manager",
        "sales_operator",
        "purchasing_manager",
        "purchasing_operator",
        "warehouse_manager",
        "operations_manager",
        "employee",
        "finance_preparer",
        "people_manager",
        "hr_admin",
        "payroll_preparer",
        "payroll_approver",
        "finance_approver",
        "treasury",
        "auditor",
      ]) {
        const person = await staff(
          `role-${workerType}-${role}`,
          role,
          department,
          workerType,
        );
        expect(
          (await activeStaff(db, company, person.userId)).level_id,
        ).toBeNull();
        expect(
          (
            await createLeave(
              { ...person, departmentId: otherDepartment },
              {
                startDate: "2026-09-14",
                days: 1,
                handoverNote: "Coverage arranged",
              },
              key(),
            )
          ).state,
        ).toBe("draft");
        const expense = await saveExpense(
          { ...person, departmentId: otherDepartment },
          null,
          expenseUpdateSchema.parse({
            personId: `person-${person.userId}`,
            expenseDate: "2026-09-07",
            merchant: "Travel provider",
            receiptReference: "T-001",
            businessPurpose: "Visit delivery partner",
            currency: "THB",
            amount: "100",
            categoryAccountId: account,
            expectedVersion: 1,
          }),
          key(),
        );
        const claim = await getExpense(person, String(expense.id));
        expect(claim.department_id).toBe(department);
        expect(claim.status).toBe("draft");
      }
    }
  });
  it("uses the reporting manager and engagement scope, requires ordered independent HR, preserves scope across workspaces", async () => {
    requester = { ...requester, departmentId: otherDepartment };
    const id = await leave();
    await submit(id);
    let detail = await getLeave("h001", id, requester);
    expect(detail.department_id).toBe(department);
    expect(detail.approval.steps.map((s) => s.approver_user_id)).toEqual([
      head.userId,
      hr.userId,
    ]);
    await expect(
      approveLeave(
        "h001",
        id,
        leaveDecisionSchema.parse({ expectedVersion: 2, note: "Too early" }),
        key(),
        hr,
      ),
    ).rejects.toMatchObject({ status: 403 });
    await expect(getLeave("h001", id, outsider)).rejects.toMatchObject({
      status: 404,
    });
    await approveLeave(
      "h001",
      id,
      leaveDecisionSchema.parse({ expectedVersion: 2, note: "Department approved" }),
      key(),
      head,
    );
    detail = await getLeave("h001", id, requester);
    expect(detail.state).toBe("pending_approval");
    expect(detail.permittedActions).toContain("cancel");
    expect(detail.approval.currentApprover?.approver_user_id).toBe(hr.userId);
    await expect(
      approveLeave(
        "h001",
        id,
        leaveDecisionSchema.parse({ expectedVersion: 3, note: "Head again" }),
        key(),
        head,
      ),
    ).rejects.toMatchObject({ status: 403 });
    await approveLeave(
      "h001",
      id,
      leaveDecisionSchema.parse({ expectedVersion: 3, note: "HR approved" }),
      key(),
      hr,
    );
    expect((await getLeave("h001", id, requester)).state).toBe("approved");
    const event = await db
      .prepare(
        "SELECT payload_json FROM outbox_events WHERE aggregate_id=? AND event_type='leave.approve' ORDER BY aggregate_version DESC LIMIT 1",
      )
      .bind(id)
      .first<{ payload_json: string }>();
    expect(JSON.parse(event!.payload_json).departmentId).toBe(department);
  });
  it("keeps drafts when routing is missing, detects cycles and escalates a head's own request", async () => {
    await db
      .prepare("UPDATE hr_engagements SET manager_person_id=NULL WHERE person_id=?")
      .bind(`person-${requester.userId}`)
      .run();
    const id = await leave();
    await submit(id);
    expect((await getLeave("h001", id, requester)).state).toBe("pending_approval");
    await setDepartmentHead(db, company, department, `person-${requester.userId}`, 1, owner.userId);
    await db.prepare("UPDATE hr_engagements SET self_service_top_level=true WHERE person_id=?").bind(`person-${requester.userId}`).run();
    let route = await requestRoute(db, company, requester.userId, "leave");
    expect(route.steps[0].userId).toBe(owner.userId);
    await db
      .prepare(
        "UPDATE hr_engagements SET manager_person_id=? WHERE person_id=?",
      )
      .bind(`person-${head.userId}`, `person-${requester.userId}`)
      .run();
    route = await requestRoute(db, company, requester.userId, "leave");
    expect(route.steps[0].userId).toBe(head.userId);
    await db
      .prepare(
        "UPDATE hr_engagements SET manager_person_id=? WHERE person_id=?",
      )
      .bind(`person-${requester.userId}`, `person-${head.userId}`)
      .run();
    expect(
      (await requestRoute(db, company, requester.userId, "leave"))
        .blockedReason,
    ).toMatch(/cycle/);
  });
  it("rejects missing, inactive and ambiguous engagement links", async () => {
    await expect(activeStaff(db, company, "unknown")).rejects.toMatchObject({
      code: "STAFF_LINK_REQUIRED",
    });
    await db
      .prepare("UPDATE hr_engagements SET status='suspended' WHERE person_id=?")
      .bind(`person-${requester.userId}`)
      .run();
    await expect(leave()).rejects.toMatchObject({
      code: "STAFF_LINK_REQUIRED",
    });
    await db
      .prepare(
        "UPDATE hr_engagements SET status='active',end_date='2020-01-02' WHERE person_id=?",
      )
      .bind(`person-${requester.userId}`)
      .run();
    await expect(leave()).rejects.toMatchObject({
      code: "STAFF_LINK_REQUIRED",
    });
  });
  it("blocks missing reporting managers and independent HR explicitly", async () => {
    await db
      .prepare("UPDATE hr_engagements SET manager_person_id=NULL WHERE person_id=?")
      .bind(`person-${requester.userId}`)
      .run();
    expect(
      (await requestRoute(db, company, requester.userId, "leave"))
        .blockedReason,
    ).toMatch(/reporting manager/);
    await db
      .prepare("UPDATE hr_engagements SET manager_person_id=? WHERE person_id=?")
      .bind(`person-${head.userId}`, `person-${requester.userId}`)
      .run();
    await db
      .prepare("UPDATE assignments SET revoked_at=1 WHERE id=?")
      .bind(hr.assignmentId)
      .run();
    expect(
      (await requestRoute(db, company, requester.userId, "leave"))
        .blockedReason,
    ).toMatch(/HR reviewer/);
    expect(
      (await requestRoute(db, company, requester.userId, "expense")).steps,
    ).toHaveLength(1);
  });
  it("starts fresh cycles after rejection and allows cancellation before HR final approval", async () => {
    const id = await leave();
    await submit(id);
    await transitionLeave(
      head,
      id,
      leaveLifecycleSchema.parse({ action: "reject", expectedVersion: 2, note: "Correct handover" }),
      key(),
    );
    await submit(id, 3);
    let detail = await getLeave("h001", id, requester);
    expect(detail.approval.instance?.cycle).toBe(2);
    expect(detail.approval.history).toHaveLength(1);
    await approveLeave(
      "h001",
      id,
      leaveDecisionSchema.parse({ expectedVersion: 4, note: "Department okay" }),
      key(),
      head,
    );
    await transitionLeave(
      requester,
      id,
      leaveLifecycleSchema.parse({ action: "cancel", expectedVersion: 5, note: "Dates changed" }),
      key(),
    );
    detail = await getLeave("h001", id, requester);
    expect(detail.state).toBe("cancelled");
    await expect(
      approveLeave(
        "h001",
        id,
        leaveDecisionSchema.parse({ expectedVersion: 6, note: "Too late" }),
        key(),
        hr,
      ),
    ).rejects.toMatchObject({ status: 403 });
  });
  it("commits one concurrent decision, replays retries, and rejects stale versions", async () => {
    const id = await leave();
    await submit(id);
    const input = { expectedVersion: 2, note: "Department reviewed" },
      command = key();
    const result = await approveLeave("h001", id, leaveDecisionSchema.parse(input), command, head);
    expect(await approveLeave("h001", id, leaveDecisionSchema.parse(input), command, head)).toEqual(
      result,
    );
    const outcomes = await Promise.allSettled([
      approveLeave(
        "h001",
        id,
        leaveDecisionSchema.parse({ expectedVersion: 3, note: "Approved" }),
        key(),
        hr,
      ),
      approveLeave(
        "h001",
        id,
        leaveDecisionSchema.parse({ expectedVersion: 3, note: "Approved" }),
        key(),
        hr,
      ),
    ]);
    expect(outcomes.filter((o) => o.status === "fulfilled")).toHaveLength(1);
    expect(
      (await getLeave("h001", id, requester)).approval.history,
    ).toHaveLength(2);
  });
  it("rolls back a decision when the HR grant is revoked after preparation", async () => {
    const id = await leave();
    await submit(id);
    await approveLeave(
      "h001",
      id,
      leaveDecisionSchema.parse({ expectedVersion: 2, note: "Okay" }),
      key(),
      head,
    );
    const command = key();
    const prepared = await prepareDecision(
      db,
      hr,
      command,
      "leave",
      id,
      true,
      "Okay",
      3,
    );
    await db
      .prepare("UPDATE assignments SET revoked_at=? WHERE id=?")
      .bind(Date.now(), hr.assignmentId)
      .run();
    await expect(
      commitWorkflowCommand(
        db,
        hr,
        command,
        "leave.approve",
        {},
        id,
        4,
        { state: "approved" },
        prepared.statements,
      ),
    ).rejects.toMatchObject({ status: 409 });
    expect(
      (await getLeave("h001", id, requester)).approval.history,
    ).toHaveLength(1);
    expect(
      await db
        .prepare("SELECT 1 FROM command_receipts WHERE command_id=?")
        .bind(command)
        .first(),
    ).toBeNull();
  });
  it("rejects a route changed between resolution and atomic submission", async () => {
    const id = await leave(),
      command = key(),
      route = await requestRoute(db, company, requester.userId, "leave");
    const prepared = await openApproval(
      db,
      command,
      "leave",
      id,
      "request",
      requester.userId,
      null,
      route,
      2,
    );
    await db.prepare("UPDATE hr_engagements SET manager_person_id=?,version=version+1 WHERE person_id=?").bind(`person-${worker.userId}`,`person-${requester.userId}`).run();
    await expect(
      commitWorkflowCommand(
        db,
        requester,
        command,
        "leave.submit",
        {},
        id,
        2,
        { state: "pending_approval" },
        prepared.statements,
      ),
    ).rejects.toMatchObject({ status: 409 });
    expect(
      (await approvalView(db, "leave", id, requester)).instance,
    ).toBeNull();
  });
  it("initializes pending legacy routes once, preserving earlier decisions and record scope", async () => {
    const id = await leave();
    await db
      .prepare(
        "UPDATE leave_requests SET state='pending_approval',department_id=?,decision_note='Legacy review note' WHERE id=?",
      )
      .bind(otherDepartment, id)
      .run();
    await db
      .prepare(
        "INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,blocked_reason,created_at,updated_at) VALUES(?,?,'leave',?,'request',1,?,'blocked','Route configuration required',1,1)",
      )
      .bind(`legacy-${id}`, company, id, requester.userId)
      .run();
    await Promise.all([
      approvalView(db, "leave", id, requester),
      approvalView(db, "leave", id, head),
    ]);
    const row = await getLeave("h001", id, requester);
    expect(row.version).toBe(2);
    expect(row.department_id).toBe(department);
    expect(row.decision_note).toBe("Legacy review note");
    expect(row.approval.steps).toHaveLength(2);
    expect(row.approval.history.map((d) => d.action)).toEqual(["initialize"]);
    await approveLeave(
      "h001",
      id,
      leaveDecisionSchema.parse({ expectedVersion: 2, note: "Department review" }),
      key(),
      head,
    );
    expect((await getLeave("h001", id, requester)).state).toBe(
      "pending_approval",
    );
  });
  it("administratively reroutes unavailable approvers with evidence and still enforces HR eligibility", async () => {
    const id = await leave();
    await submit(id);
    await db
      .prepare("UPDATE hr_engagements SET status='suspended' WHERE person_id=?")
      .bind(`person-${head.userId}`)
      .run();
    let view = await approvalView(db, "leave", id, requester);
    expect(view.blockedReason).toBeTruthy();
    await rerouteApproval(
      db,
      owner,
      view.instance!.id,
      {
        expectedVersion: 2,
        instanceVersion: view.instance!.version,
        approverUserId: worker.userId,
        reason: "Head unavailable; designated replacement",
      },
      key(),
    );
    await db.prepare("UPDATE assignments SET role='people_manager' WHERE id=?").bind(worker.assignmentId).run();
    worker.role = "people_manager";
    await approveLeave(
      "h001",
      id,
      leaveDecisionSchema.parse({ expectedVersion: 3, note: "Replacement approval" }),
      key(),
      worker,
    );
    view = await approvalView(db, "leave", id, requester);
    await expect(
      rerouteApproval(
        db,
        owner,
        view.instance!.id,
        {
          expectedVersion: 4,
          instanceVersion: view.instance!.version,
          approverUserId: outsider.userId,
          reason: "Not an HR administrator",
        },
        key(),
      ),
    ).rejects.toMatchObject({ status: 422 });
    expect(view.history.map((d) => d.action)).toEqual(["reroute", "approve"]);
  });
});
describe("Projects, task phases and evidence boundaries", () => {
  it("creates an ordinary task without a deadline or reviewers and lets the assignee finish it directly", async () => {
    const input = taskSchema.parse({
      title: "Prepare meeting room",
      assigneeUserId: worker.userId,
    });
    expect(input.dueAt).toBeNull();
    const created = await saveTask(db, requester, null, input, key());
    expect(created).toMatchObject({ state: "ready", version: 1 });
    const record = await getTask(db, worker, String(created.id));
    expect(record.due_at).toBeNull();
    expect((await taskDetail(db, worker, record.id)).permittedActions).toContain("complete");
    await action(worker, record.id, "complete", "");
    expect((await getTask(db, worker, record.id)).state).toBe("completed");
    const approvals = await db.prepare("SELECT COUNT(*)::int count FROM approval_instances WHERE record_type='task' AND record_id=?")
      .bind(record.id).first<{ count: number }>();
    expect(approvals?.count).toBe(0);
  });
  it("updates an ordinary task without introducing a review cycle", async () => {
    const created = await saveTask(db, requester, null, taskSchema.parse({
      title: "Prepare display", assigneeUserId: worker.userId,
    }), key());
    const revised = await saveTask(db, requester, String(created.id), taskSchema.parse({
      title: "Prepare entrance display", assigneeUserId: worker.userId,
      dueAt: "2026-10-02T02:00:00Z", expectedVersion: 1,
    }), key(), true);
    expect(revised).toMatchObject({ state: "ready", version: 2 });
    const record = await getTask(db, worker, String(created.id));
    expect(record.due_at).toBe(Date.parse("2026-10-02T02:00:00Z"));
    expect(record.revision).toBe(2);
  });
  it("keeps approval and due date requirements on reviewed tasks and routine templates", async () => {
    expect(taskSchema.safeParse({
      title: "Review delivery", assigneeUserId: worker.userId,
      completionApprovers: [head.userId],
    }).success).toBe(false);
    expect(templateSchema.safeParse({
      title: "Weekly review", assigneeUserId: worker.userId,
    }).success).toBe(false);
    const id = await task();
    const row = await getTask(db, requester, id);
    await expect(saveTask(db, requester, id, taskSchema.parse({
      title: "Remove review", assigneeUserId: worker.userId,
      expectedVersion: row.version,
    }), key())).rejects.toMatchObject({ code: "TASK_REVIEW_REQUIRED" });
  });
  it("project members create project tasks while unrelated staff cannot read them", async () => {
    const p = await seedProjectFor(
      db,
      requester,
      null,
      projectSchema.parse({
        title: "Shipping project",
        memberUserIds: [worker.userId],
      }),
      key(),
    );
    const created = await saveTask(
      db,
      worker,
      null,
      taskSchema.parse({
        title: "Member-created task",
        assigneeUserId: head.userId,
        projectId: p.id,
        dueAt: "2026-10-01T02:00:00Z",
        completionApprovers: [requester.userId],
      }),
      key(),
    );
    await expect(
      getTask(db, outsider, String(created.id)),
    ).rejects.toMatchObject({ status: 404 });
  });
  it("blocks task completion when a configured approver is unavailable", async () => {
    const id = await task();
    await action(requester, id, "submit");
    await action(worker, id, "start");
    await db
      .prepare("UPDATE hr_engagements SET status='suspended' WHERE person_id=?")
      .bind(`person-${head.userId}`)
      .run();
    const detail = await taskDetail(db, worker, id);
    expect(detail.blockedReason).toBeTruthy();
    expect(detail.permittedActions).not.toContain("complete");
  });
});
describe("Reusable levels and routine scheduling", () => {
  it("scopes Administration sections without granting staff approval management or beta ERP tools", async () => {
    const staffAccess = await administrationAccess(worker);
    expect(staffAccess.sections).toEqual(["feedback"]);
    expect(staffAccess.manageOrganization).toBe(false);
    expect((await administrationAccess(hr)).sections).toEqual([
      "people",
      "organization",
      "feedback",
    ]);
    expect((await administrationAccess(owner)).sections).toEqual([
      "people",
      "organization",
      "feedback",
    ]);
    expect(
      (await administrationAccess({ ...worker, beta: true })).sections,
    ).toEqual(["feedback"]);
    expect(
      (await administrationAccess({ ...owner, beta: true })).sections,
    ).toEqual([
      "people",
      "organization",
      "feedback",
    ]);
    expect(
      (
        await administrationAccess({
          ...owner,
          branchId: null,
          departmentId: null,
          scope: {
            kind: "holding",
            holdingId: "h001",
            holdingSlug: "test",
            holdingName: "Test",
            companyId: company,
          },
        })
      ).sections,
    ).toEqual([
      "people",
      "organization",
      "approvals",
      "usage",
      "ai",
      "feedback",
    ]);
  });
});

it('refreshes a persisted Work snapshot after independently committed task assignment and state changes', async () => {
  const { workSnapshot } = await import("@erpx/work-projection-server/public/work-items");
  const { closeRedisCache } = await import("@erpx/platform-runtime-server/adapters/runtime/redis-cache");
  const redisUrl = process.env.ERPX_REDIS_URL;
  vi.stubEnv('NODE_ENV', 'development');
  try {
    const id = await task([], []);
    const before = await workSnapshot(worker);
    expect(before.unavailableSources).toEqual([]);
    expect(await workSnapshot(worker)).toEqual(before);
    expect((await workSnapshot(worker)).items.find(item => item.id === id)?.canAct).toBe(true);
    // Direct SQL represents an independently committed writer/job, not Redis invalidation in the API.
    await db.prepare('UPDATE staff_tasks SET assignee_user_id=?,version=version+1 WHERE id=?').bind(requester.userId, id).run();
    expect((await workSnapshot(worker)).items.find(item => item.id === id)?.canAct).not.toBe(true);
    expect((await workSnapshot(requester)).items.find(item => item.id === id)?.canAct).toBe(true);
    // Fail only this test process's ERPX Redis client; keep the shared native service running.
    process.env.ERPX_REDIS_URL = 'redis://127.0.0.1:1';
    await db.prepare("UPDATE staff_tasks SET state='cancelled',version=version+1,updated_at=? WHERE id=?").bind(Date.now(), id).run();
    expect((await workSnapshot(requester)).items.find(item => item.id === id)?.status).toBe('cancelled');
    if (redisUrl) process.env.ERPX_REDIS_URL = redisUrl;
    expect((await workSnapshot(requester)).items.find(item => item.id === id)?.status).toBe('cancelled');
  } finally { if (redisUrl === undefined) delete process.env.ERPX_REDIS_URL; else process.env.ERPX_REDIS_URL = redisUrl; await closeRedisCache(); vi.unstubAllEnvs(); }
});

// Raw Company duties deliberately do not use purchased, rollout or actor Work lists.
async function rawWorkObservation(packageId='work',now=Date.now()){
 const {withPackageSettlementSources}=await import('@erpx/commercial-server/public/package-settlement-sources'),operations=await import('@erpx/operations-server/public/work-package-obligations'),collaboration=await import('@erpx/collaboration-server/public/work-package-obligations');
 return withPackageSettlementSources(db,company,[lock=>operations.lockWorkOperationsPackageObligationSources(db,lock),lock=>collaboration.lockWorkCollaborationPackageObligationSources(db,lock)],async database=>{
  const input={companyId:company,packageId,packageVersion:1,now},operation=packageId==='work-messages'?null:await operations.workOperationsPackageObligations(db,database,{...input,moduleId:'operations'}),social=await collaboration.workCollaborationPackageObligations(db,database,{...input,moduleId:'collaboration'});
  return {operations:operation,collaboration:social,total:(operation?.outstanding??0)+social.outstanding};
 });
}
it('rawWork observes ordinary owned tasks and exact waiting deliveries once while excluding Project tasks and Leave approval foundations',async()=>{
 expect((await rawWorkObservation()).total).toBe(0);
 const ordinary=await task([],[]),project=await seedProjectFor(db,requester,null,projectSchema.parse({title:'Separate purchased Project source',memberUserIds:[worker.userId]}),key()),projectTask=await saveTask(db,requester,null,taskSchema.parse({title:'Only actual Project work',assigneeUserId:worker.userId,projectId:String(project.id),dueAt:'2026-10-01T02:00:00Z'}),key());
 const leaveId=await leave();await submit(leaveId);
 const ordinaryNotice=key(),projectNotice=key(),leaveNotice=key();await db.batch([
  db.prepare("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,'task',?,1,'Actual pending Work delivery',?)").bind(ordinaryNotice,company,worker.userId,ordinary,Date.now()),
  db.prepare("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,'task',?,1,'Project foundation delivery',?)").bind(projectNotice,company,worker.userId,String(projectTask.id),Date.now()),
  db.prepare("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,'leave',?,1,'People foundation delivery',?)").bind(leaveNotice,company,head.userId,leaveId,Date.now())]);
 const current=await rawWorkObservation();expect(current.operations?.outstanding).toBe(1);expect(current.collaboration.outstanding).toBe(2);expect(current.total).toBe(3);expect(await db.prepare('SELECT count(*) n FROM inbox_deliveries WHERE id=?').bind(ordinaryNotice).first('n')).toBe(1);
 await action(requester,ordinary,'cancel','Original owner closes unnecessary ordinary task');const deliveries=(await db.prepare("SELECT id,user_id FROM staff_notifications WHERE company_id=? AND record_type='task' AND record_id=? AND read_at IS NULL").bind(company,ordinary).all<{id:string;user_id:string}>()).results;for(const delivery of deliveries){const recipient=[requester,head,hr,owner,worker,outsider].find(actor=>actor.userId===delivery.user_id);expect(recipient).toBeDefined();await changeInboxStateNative(recipient!,delivery.id,{read:true});}
 const terminal=await rawWorkObservation();expect(terminal.total).toBe(0);expect((await getTask(db,requester,String(projectTask.id))).state).not.toBe('cancelled');expect(await db.prepare('SELECT state FROM leave_requests WHERE id=?').bind(leaveId).first('state')).toBe('pending_approval');expect(terminal.operations?.revision).not.toBe(current.operations?.revision);expect(JSON.stringify(terminal)).not.toContain('Inspect deliveries');
});
it('rawWork keeps a published future routine and paused unfinished schedule as real duties under addon scope and rejects an unminted or foreign source lease',async()=>{
 const {workOperationsPackageObligations}=await import('@erpx/operations-server/public/work-package-obligations'),{withPackageSettlementSources}=await import('@erpx/commercial-server/public/package-settlement-sources'),{lockWorkOperationsPackageObligationSources}=await import('@erpx/operations-server/public/work-package-obligations');const input={companyId:company,packageId:'work-routines',packageVersion:1,moduleId:'operations',now:Date.now()};
 await expect(db.transaction(database=>workOperationsPackageObligations(db,database,input))).rejects.toThrow('WORK_OPERATIONS_OBLIGATION_SOURCE_REQUIRED');await expect(withPackageSettlementSources(db,company,[lock=>lockWorkOperationsPackageObligationSources(db,lock)],database=>workOperationsPackageObligations(db,database,{...input,companyId:'foreign-company'}))).rejects.toThrow('WORK_OPERATIONS_OBLIGATION_SOURCE_REQUIRED');
 const {template}=await seedRoutineFor(db,requester,{title:'Published future real Work routine',assigneeUserId:worker.userId,completionApprovers:[head.userId]}),schedule=await seedRoutineSchedule(db,{templateId:template.id,companyId:company,startDate:'2030-01-01',state:'paused',nextOccurrenceAt:Date.parse('2030-01-01T02:00:00Z')});
 const pending=await rawWorkObservation('work-routines');expect(pending.operations?.outstanding).toBe(2);expect(pending.total).toBe(2);expect(await db.prepare('SELECT state FROM routine_schedules WHERE id=?').bind(schedule.id).first('state')).toBe('paused');
 await db.prepare("UPDATE routine_schedules SET state='ended',next_occurrence_at=NULL,version=version+1 WHERE id=?").bind(schedule.id).run();expect((await rawWorkObservation('work-routines')).operations?.outstanding).toBeGreaterThanOrEqual(2); // A forged ended label is not an original owner settlement; the published source also remains open.
});
it('rawWork messages distinguish an original atomic posted-message history receipt from unresolved native source lineage without reading another product inbox',async()=>{
 await applyMigrations(env.CONTROL_DB,env.CONTROL_TEST_MIGRATIONS);for(const actor of [owner,worker])await env.CONTROL_DB.prepare('INSERT INTO "user"(id,name,email,emailVerified,createdAt,updatedAt) VALUES(?,?,?,1,1,1)').bind(actor.userId,actor.name,`${actor.userId}@example.invalid`).run();const {createMessagingRoom,sendMessagingMessage,roomSchema,messageSchema}=await import('@erpx/collaboration-server/public/messaging');const room=await createMessagingRoom(db,owner,roomSchema.parse({kind:'direct',members:[worker.userId]}),key()),message=await sendMessagingMessage(db,owner,String(room.id),messageSchema.parse({body:'Actual atomically posted private message'}),key());
 const posted=await rawWorkObservation('work-messages');expect(posted.total).toBe(0);expect(posted.operations).toBeNull();expect(JSON.stringify(posted)).not.toContain('Actual atomically posted private message');
 await db.prepare('INSERT INTO messaging_messages(id,room_id,seq,sender_id,sender_name,body,created_at) VALUES(?,?,999,?,?,?,?)').bind(key(),String(room.id),owner.userId,owner.name,'Unknown unreceipted source',Date.now()).run();const invalid=await rawWorkObservation('work-messages');expect(invalid.collaboration.outstanding).toBe(1);expect(invalid.collaboration.revision).not.toBe(posted.collaboration.revision);expect(await db.prepare('SELECT id FROM messaging_messages WHERE id=?').bind(String(message.id)).first('id')).toBe(message.id);
});

async function workPackageState(state:'active'|'draining'='active'){
 const {packageGrantStore,readCompanyPackageGrants}=await import('@erpx/commercial-server/public/package-grants'),grants=await readCompanyPackageGrants(db,company),prior=grants.find(grant=>grant.packageId==='work'),store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-work-package-provider'}),obligations:async()=>{throw Error('Work withdrawal requires its real registered owner sources');}});
 return store.apply({expectedVersion:prior?.version??0,idempotencyKey:key(),grant:{companyId:company,packageId:'work',packageVersion:1,state,startsAt:0,endsAt:null,version:(prior?.version??0)+1,reason:'Actual Work owner lifecycle fixture',evidence:'test:work-native-owner-source'}});
}
async function workWithdrawalInput(){const {readCompanyPackageGrants,packageGrantRevision}=await import('@erpx/commercial-server/public/package-grants'),grants=await readCompanyPackageGrants(db,company),prior=grants.find(grant=>grant.packageId==='work')!;return {companyId:company,expectedRevision:packageGrantRevision(company,grants),idempotencyKey:key(),changes:[{expectedVersion:prior.version,grant:{...prior,state:'inactive' as const,version:prior.version+1,reason:'Original Work duties settled',evidence:'test:work-normal-preview-apply'}}]};}
async function workWithdrawalReview(input:Awaited<ReturnType<typeof workWithdrawalInput>>,apply=false){const {withOwnerPackageObligations,ownerPackageObligations}=await import('@erpx/commercial-server/public/owner-package-obligations'),{packageGrantStore}=await import('@erpx/commercial-server/public/package-grants'),store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-work-package-provider'}),obligations:(database,companyId,packageId)=>ownerPackageObligations(db,database,companyId,packageId)});return withOwnerPackageObligations(db,{companyId:company,packageId:'work',packageVersion:1},database=>apply?store.batch.applyIn(database,input,async()=>{}):store.batch.previewIn(database,input));}
async function readOriginalTaskNotices(id:string){const deliveries=(await db.prepare("SELECT id,user_id FROM staff_notifications WHERE company_id=? AND record_type='task' AND record_id=? AND read_at IS NULL").bind(company,id).all<{id:string;user_id:string}>()).results;for(const delivery of deliveries){const recipient=[requester,head,hr,owner,worker,outsider].find(actor=>actor.userId===delivery.user_id);expect(recipient).toBeDefined();await changeInboxStateNative(recipient!,delivery.id,{read:true});}}
it('rawWork normal registered Preview Apply retains history only after actual owner cancellation and pending Work delivery review',async()=>{
 await workPackageState();const ordinary=await task([],[]);await workPackageState('draining');await expect(workWithdrawalReview(await workWithdrawalInput())).rejects.toThrow('PACKAGE_OBLIGATIONS_REMAIN');
 await action(requester,ordinary,'cancel','Original Work source no longer required');await expect(workWithdrawalReview(await workWithdrawalInput())).rejects.toThrow('PACKAGE_OBLIGATIONS_REMAIN');await readOriginalTaskNotices(ordinary);expect((await rawWorkObservation()).total).toBe(0);
 const input=await workWithdrawalInput(),preview=await workWithdrawalReview(input),applied=await workWithdrawalReview(input,true);expect(applied).toEqual(preview);expect(await workWithdrawalReview(input,true)).toEqual(applied);
 const {readPurchasedAccess}=await import('@erpx/commercial-server/public/purchase-command-boundary');expect(await readPurchasedAccess(db,'enforced',{companyId:company,capability:'work.actions'})).toMatchObject({newWork:false,settleExisting:false,history:true});expect((await getTask(db,requester,ordinary)).state).toBe('cancelled');
 const {withOwnerPackageObligations,readOwnerPackageObligations}=await import('@erpx/commercial-server/public/owner-package-obligations');const messages=await withOwnerPackageObligations(db,{companyId:company,packageId:'work-messages',packageVersion:1},database=>readOwnerPackageObligations(db,database,{companyId:company,packageId:'work-messages',packageVersion:1,now:Date.now()}));expect(messages.observations.map(row=>row.moduleId)).toEqual(['collaboration']);
});
it('rawWork rejects an actual late deferred ordinary task duty and rolls the normal withdrawal history audit receipt and owner row back before exact retry',async()=>{
 await workPackageState();await workPackageState('draining');expect((await rawWorkObservation()).total).toBe(0);const input=await workWithdrawalInput(),fn=`work_withdrawal_${key().replaceAll('-','')}`,late=`late-work-${key()}`,tables=['company_package_grants','company_package_grant_events','company_package_history_rights','company_package_change_sets','company_package_revisions','company_package_review_evidence','staff_tasks'],snapshot=()=>Promise.all(tables.map(async table=>(await db.prepare(`SELECT row_to_json(r)::text image FROM ${table} r ORDER BY row_to_json(r)::text`).all()).results)),before=await snapshot();
 await db.exec(`CREATE SEQUENCE ${fn}_attempt;CREATE FUNCTION ${fn}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fn}_attempt');INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,assignee_user_id,due_at,created_at,updated_at) VALUES('${late}','${company}','${branch}','${department}','Actual deferred Work duty','${requester.userId}','${worker.userId}',1,1,1);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fn} AFTER UPDATE ON company_package_grants DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.company_id='${company}' AND NEW.package_id='work' AND NEW.state='inactive') EXECUTE FUNCTION ${fn}()`);
 try{await expect(workWithdrawalReview(input,true)).rejects.toThrow('PACKAGE_OBLIGATIONS_REMAIN');expect(await snapshot()).toEqual(before);expect(await db.prepare(`SELECT is_called FROM ${fn}_attempt`).first('is_called')).toBe(true);}finally{await db.exec(`DROP TRIGGER ${fn} ON company_package_grants;DROP FUNCTION ${fn}();DROP SEQUENCE ${fn}_attempt`);}
 const preview=await workWithdrawalReview(input);expect(await workWithdrawalReview(input,true)).toEqual(preview);expect(await workWithdrawalReview(input,true)).toEqual(preview);
});

it('purchasedWork ordinary task keeps original modules-empty staff and independent owner policy across no purchase active draining inactive and exact history replay',async()=>{
 vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');const input=taskSchema.parse({title:'Actual ordinary purchased Work',assigneeUserId:worker.userId,startApprovers:[],completionApprovers:[]}),command=key();await expect(saveTask(db,requester,null,input,command)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});expect(await db.prepare('SELECT id FROM staff_tasks WHERE id=?').bind(`task-${command}`).first()).toBeNull();
 await workPackageState();const created=await saveTask(db,requester,null,input,command),id=String(created.id);expect(requester.modules).toEqual([]);expect((await getTask(db,worker,id)).state).toBe('ready');await expect(taskDetail(db,outsider,id)).rejects.toMatchObject({status:404});
 await workPackageState('draining');await expect(saveTask(db,requester,id,taskSchema.parse({...input,expectedVersion:1,title:'Unlicensed later amendment'}),key(),true)).rejects.toMatchObject({code:'PACKAGE_DRAINING'});expect((await taskDetail(db,requester,id)).permittedActions).not.toContain('edit');
 await action(worker,id,'start','Start the original retained Work');await action(worker,id,'complete','Original ordinary work is complete');await readOriginalTaskNotices(id);const withdrawal=await workWithdrawalInput();await workWithdrawalReview(withdrawal);await workWithdrawalReview(withdrawal,true);expect((await getTask(db,requester,id)).state).toBe('completed');expect((await taskDetail(db,requester,id)).permittedActions).toEqual([]);expect(await saveTask(db,requester,null,input,command)).toEqual(created);expect(await db.prepare('SELECT count(*) n FROM command_receipts WHERE command_id=?').bind(command).first('n')).toBe(1);
 await expect(saveTask(db,requester,null,{...input,title:'No new inactive Work'},key())).rejects.toMatchObject({code:'PACKAGE_INACTIVE'});
});
it('purchasedWork chooses actual stored Project ownership and keeps Projects-only worker foundation with no Work or People purchase before list limits',async()=>{
 const ordinary=await task([],[]);const {packageGrantStore}=await import('@erpx/commercial-server/public/package-grants'),store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-project-foundation-provider'}),obligations:async()=>{throw Error('Not a withdrawal');}});await store.apply({expectedVersion:0,idempotencyKey:key(),grant:{companyId:company,packageId:'projects',packageVersion:1,state:'active',startsAt:0,endsAt:null,version:1,reason:'Only actual Projects foundation',evidence:'test:project-only-work-boundary'}});
 vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_PROJECTS_PACKAGE_ENFORCEMENT','enforced');const project=await seedProjectFor(db,requester,null,projectSchema.parse({title:'Actual Project owner only',memberUserIds:[worker.userId]}),key()),projectInput=taskSchema.parse({title:'Included Project task',assigneeUserId:worker.userId,projectId:String(project.id),dueAt:'2026-10-01T02:00:00Z'}),projectTask=await saveTask(db,requester,null,projectInput,key());
 expect((await getTask(db,worker,String(projectTask.id))).project_id).toBe(project.id);await expect(getTask(db,requester,ordinary)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});await expect(saveTask(db,requester,ordinary,taskSchema.parse({...projectInput,expectedVersion:1}),key(),true)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});await expect(saveTask(db,requester,String(projectTask.id),taskSchema.parse({...projectInput,projectId:null,expectedVersion:1}),key(),true)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});
 await db.prepare("INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,assignee_user_id,due_at,created_at,updated_at) SELECT 'unlicensed-'||?||'-'||generate_series,?,?,?,'Newer unlicensed ordinary Work',?,?,1,1,?::bigint+generate_series FROM generate_series(1,300)").bind(key(),company,branch,department,requester.userId,worker.userId,Date.now()+10000).run();expect((await listTasks(db,requester)).map(row=>row.id)).toEqual([projectTask.id]);expect((await taskDetail(db,requester,String(projectTask.id))).task.id).toBe(projectTask.id);expect(await db.prepare('SELECT package_id FROM company_package_grants WHERE company_id=? ORDER BY package_id').bind(company).all()).toMatchObject({results:[{package_id:'projects'}]});
});
it('purchasedWork repeats actual task source and current IAM after all deferred effects with whole owner rollback before exact retry',async()=>{
 await workPackageState();vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');
 for(const fault of ['source','authority'] as const){const created=await saveTask(db,requester,null,taskSchema.parse({title:`Initial ${fault} Work source`,assigneeUserId:worker.userId,startApprovers:[],completionApprovers:[]}),key()),id=String(created.id),command=key(),input=taskSchema.parse({title:`Reviewed ${fault} task update`,assigneeUserId:worker.userId,startApprovers:[],completionApprovers:[],expectedVersion:1}),fn=`work_task_${key().replaceAll('-','')}`,tables=['staff_tasks','staff_task_delegations','assignments','command_receipts','audit_events','outbox_events','staff_notifications','approval_instances','approval_steps','approval_decisions'],snapshot=()=>Promise.all(tables.map(async table=>(await db.prepare(`SELECT row_to_json(r)::text image FROM ${table} r ORDER BY row_to_json(r)::text`).all()).results)),before=await snapshot(),effect=fault==='source'?`UPDATE staff_tasks SET title='Unreviewed deferred source' WHERE id='${id}'`:`UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${requester.assignmentId}'`;
  await db.exec(`CREATE SEQUENCE ${fn}_attempt;CREATE FUNCTION ${fn}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fn}_attempt');${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fn} AFTER INSERT ON command_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fn}()`);
  try{await expect(saveTask(db,requester,id,input,command,true)).rejects.toMatchObject({code:fault==='source'?'WORK_TASK_SOURCE_CHANGED':'WORK_TASK_AUTHORITY_CHANGED'});expect(await snapshot()).toEqual(before);expect(await db.prepare(`SELECT is_called FROM ${fn}_attempt`).first('is_called')).toBe(true);}finally{await db.exec(`DROP TRIGGER ${fn} ON command_receipts;DROP FUNCTION ${fn}();DROP SEQUENCE ${fn}_attempt`);}
  const accepted=await saveTask(db,requester,id,input,command,true);expect(await saveTask(db,requester,id,input,command,true)).toEqual(accepted);expect(await db.prepare('SELECT count(*) n FROM command_receipts WHERE command_id=?').bind(command).first('n')).toBe(1);expect((await getTask(db,requester,id)).title).toBe(input.title);
 }
});
it('purchasedWork repeats actual capability time after deferred task effects and preserves original grants and exact command before a normal renewal retry',async()=>{
 await workPackageState();const {packageGrantStore,readCompanyPackageGrants}=await import('@erpx/commercial-server/public/package-grants'),prior=(await readCompanyPackageGrants(db,company)).find(grant=>grant.packageId==='work')!,store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-work-expiry-provider'}),obligations:async()=>{throw Error('Expiry fixture extends no settlement');}});await store.apply({expectedVersion:prior.version,idempotencyKey:key(),grant:{...prior,version:prior.version+1,endsAt:Date.now()+5000,reason:'Bounded actual current capability clock',evidence:'test:work-natural-expiry'}});
 vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');const input=taskSchema.parse({title:'Purchase must remain current through original effects',assigneeUserId:worker.userId,startApprovers:[],completionApprovers:[]}),command=key(),id=`task-${command}`,fn=`work_purchase_${key().replaceAll('-','')}`,tables=['company_package_grants','company_package_grant_events','staff_tasks','command_receipts','audit_events','outbox_events','staff_notifications'],snapshot=()=>Promise.all(tables.map(async table=>(await db.prepare(`SELECT row_to_json(r)::text image FROM ${table} r ORDER BY row_to_json(r)::text`).all()).results)),before=await snapshot();
 await db.exec(`CREATE SEQUENCE ${fn}_attempt;CREATE FUNCTION ${fn}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fn}_attempt');PERFORM pg_sleep(5.2);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fn} AFTER INSERT ON command_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fn}()`);
 try{await expect(saveTask(db,requester,null,input,command)).rejects.toMatchObject({code:'PACKAGE_CAPABILITY_CHANGED'});expect(await snapshot()).toEqual(before);expect(await db.prepare(`SELECT is_called FROM ${fn}_attempt`).first('is_called')).toBe(true);}finally{await db.exec(`DROP TRIGGER ${fn} ON command_receipts;DROP FUNCTION ${fn}();DROP SEQUENCE ${fn}_attempt`);}
 await workPackageState();const result=await saveTask(db,requester,null,input,command);expect(result.id).toBe(id);expect(await saveTask(db,requester,null,input,command)).toEqual(result);
});

async function workRoutinePackage(state:'active'|'draining'='active'){
 const {packageGrantStore,readCompanyPackageGrants}=await import('@erpx/commercial-server/public/package-grants'),prior=(await readCompanyPackageGrants(db,company)).find(row=>row.packageId==='work-routines');return packageGrantStore(db,{authorize:async()=>({userId:'isolated-routine-provider'}),obligations:async()=>{throw Error('No synthetic routine closure');}}).apply({expectedVersion:prior?.version??0,idempotencyKey:key(),grant:{companyId:company,packageId:'work-routines',packageVersion:1,state,startsAt:0,endsAt:null,version:(prior?.version??0)+1,reason:'Original native routine source',evidence:'test:work-routine-source'}});
}
async function seedSocialPost(actor:WorkContext,input:{body:string;kind:'record'|'team';linkedModule?:string;linkedRecordId?:string}){
 const id=`social-${key()}`,now=Date.now(),command=key(),label=input.linkedRecordId?`${input.linkedRecordId} · linked`:null;
 await db.batch([
  db.prepare("INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,department_id,body,linked_module,linked_record_id,linked_record_label,state,version,last_command_id,created_at,updated_at,audience_kind) VALUES(?,?,?,?,?,NULL,NULL,?,?,?,?,'published',1,?,?,?,'company')").bind(id,input.kind,actor.userId,actor.name,actor.companyId,input.body,input.linkedModule??null,input.linkedRecordId??null,label,command,now,now),
  db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) VALUES(?,?,?,?,?,?,?)").bind(command,'social.post.publish',actor.userId,'native-seed',id,JSON.stringify({id,state:'published',version:1,commandId:command}),now),
 ]);
 return {id};
}
it('purchasedSocial classifies native linked conversation content by actual source while preserving the original linked-record Task refusal',async()=>{
 const leaveId=await leave(),{sourceSnapshot}=await import('@erpx/collaboration-server/public/social-source'),{taskSourceSchema}=await import('@erpx/collaboration-server/public/social-task'),posted=await seedSocialPost(requester,{body:'An actual authorized workplace conversation linked to my Leave',kind:'record',linkedModule:'people_payroll',linkedRecordId:leaveId}),postId=String(posted.id),team=await seedSocialPost(requester,{body:'Actual standalone native Task conversation',kind:'team'}),teamId=String(team.id),snapshot=await sourceSnapshot(db,requester,teamId,[]),nativeSource=taskSourceSchema.parse({postId:teamId,sourceVersion:1,sourceHash:snapshot.hash}),linkedSource=taskSourceSchema.parse({postId,sourceVersion:1,sourceHash:'0'.repeat(64)}),input=taskSchema.parse({title:'Actual native conversation Task',assigneeUserId:worker.userId});
 expect(await db.prepare("SELECT operation,record_id FROM command_receipts WHERE record_id=? AND operation='social.post.publish'").bind(postId).first()).toEqual({operation:'social.post.publish',record_id:postId});await expect(sourceSnapshot(db,requester,postId,[])).rejects.toMatchObject({code:'SOURCE_UNSUPPORTED'});await workPackageState();vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');for(const source of [nativeSource,linkedSource])await expect(saveTask(db,requester,null,input,key(),false,source)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});
 const {workTaskSocialPurchaseSource,workTaskSocialFileSourceRows}=await import('@erpx/collaboration-server/public/work-task-purchase-source');expect((await workTaskSocialPurchaseSource(db,company,'not-created-task',postId)).workSocial).toBe(true);
 const {packageGrantStore}=await import('@erpx/commercial-server/public/package-grants');await packageGrantStore(db,{authorize:async()=>({userId:'isolated-native-social-provider'}),obligations:async()=>{throw Error('No synthetic social closure');}}).apply({expectedVersion:0,idempotencyKey:key(),grant:{companyId:company,packageId:'work-social',packageVersion:1,state:'active',startsAt:0,endsAt:null,version:1,reason:'Actual native Social Task source',evidence:'test:native-people-linked-social'}});await expect(saveTask(db,requester,null,input,key(),false,linkedSource)).rejects.toMatchObject({code:'SOURCE_UNSUPPORTED'});expect(await db.prepare('SELECT id FROM staff_tasks WHERE id=?').bind(`task-post-${postId}`).first()).toBeNull();const created=await saveTask(db,requester,null,input,key(),false,nativeSource),id=String(created.id);expect((await getTask(db,requester,id)).id).toBe(id);const opsSql=/const SQL_PROJECT_SOCIAL_PURCHASE_SOURCES: &str = r#"(.*?)"#;/s.exec(readFileSync(resolve(process.cwd(),'modules/operations/server/src/adapters/native_operations_read_sql.rs'),'utf8'))?.[1];if(!opsSql)throw new Error('MISSING_KIND:operations_rd_project_social_purchase_sources');const previousOpsConfig=process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:company}]});vi.stubGlobal('fetch',vi.fn(async()=>new Response(JSON.stringify({data:{statements:[{sql:opsSql,values:[]}]}}),{status:200})));let socialRows:string;try{socialRows=await workTaskSocialFileSourceRows();}finally{vi.unstubAllGlobals();if(previousOpsConfig===undefined)delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=previousOpsConfig;}expect(await db.prepare(`SELECT work_social FROM (${socialRows}) native_source WHERE id=? AND company_id=?`).bind(id,company).first('work_social')).toBe(true);expect(JSON.stringify(await taskDetail(db,requester,id))).not.toContain('postsImage');
 const before=await rawWorkObservation('work-social');await db.prepare("INSERT INTO social_posts(id,kind,author_id,author_name,company_id,body,linked_module,linked_record_id,linked_record_label,state,version,last_command_id,created_at,updated_at,audience_kind) SELECT ?,'record',author_id,author_name,company_id,'Unreceipted labelled source must remain pending','people_payroll',linked_record_id,linked_record_label,'published',1,?,created_at,updated_at,audience_kind FROM social_posts WHERE id=?").bind(`unreceipted-social-${key()}`,key(),postId).run();const unknown=await rawWorkObservation('work-social');expect(unknown.collaboration.outstanding).toBe(before.collaboration.outstanding+1);expect(unknown.collaboration.revision).not.toBe(before.collaboration.revision);expect(JSON.stringify(unknown)).not.toContain('Unreceipted labelled source must remain pending');
});



it('rawWorkRoutine attributes only actual routine-source handover acknowledgement and waiting notices while ordinary Social keeps its own addon',async()=>{
 await workPackageState();await workRoutinePackage();const {packageGrantStore}=await import('@erpx/commercial-server/public/package-grants');await packageGrantStore(db,{authorize:async()=>({userId:'isolated-routine-social-provider'}),obligations:async()=>{throw Error('No synthetic Social closure');}}).apply({expectedVersion:0,idempotencyKey:key(),grant:{companyId:company,packageId:'work-social',packageVersion:1,state:'active',startsAt:0,endsAt:null,version:1,reason:'Actual independent Social control conversation',evidence:'test:routine-handover-raw'}});vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');
 const publisher:WorkContext={...requester,branchId:null,departmentId:null,scope:{kind:'holding',holdingId:'h001',holdingSlug:'test',holdingName:'Test',companyId:company},inherited:false},receiver:WorkContext={...worker,branchId:null,departmentId:null,scope:{kind:'holding',holdingId:'h001',holdingSlug:'test',holdingName:'Test',companyId:company},inherited:false};
 const {savePostDraft,publishPost}=await import('@erpx/collaboration-server/public/social-home'),{handoverAcknowledgement}=await import('@erpx/operations-server/public/handover'),date=new Date(Date.now()+7*3600000).toISOString().slice(0,10),ordinary=await task([],[]),controlDraft=await savePostDraft(db,publisher,null,{body:'Ordinary Social handover is not routine work',audience:{kind:'participants',userIds:[worker.userId]},purpose:'handover',sources:[{kind:'staff_task',id:ordinary}],expectedVersion:1},key()),control=await publishPost(db,publisher,controlDraft.id,controlDraft.version,key());
 expect((await rawWorkObservation('work-routines')).collaboration.outstanding).toBe(0);expect((await rawWorkObservation('work-social')).collaboration.outstanding).toBeGreaterThan(0);
 const {template:routine}=await seedRoutineFor(db,requester,{title:'Original captured routine authority',assigneeUserId:worker.userId,completionApprovers:[head.userId]}),run=await seedRoutineRunTask(db,{templateId:routine.id,companyId:requester.companyId,creatorUserId:requester.userId,key:key(),dueAt:Date.now()+86400000}),id=String(run.id),row=await getTask(db,requester,id),snapshot:import("@erpx/work-projection-server/public/work-items").WorkSnapshot={unavailableSources:[],items:[{id,type:'staff_task',title:row.title,detail:row.description,href:`/staff-tasks/${id}`,status:row.state,updatedAt:row.updated_at,queue:'todo'}]},before=(await rawWorkObservation('work-routines')).collaboration.outstanding,socialBefore=(await rawWorkObservation('work-social')).collaboration.outstanding,post=await seedPublishedHandover({author:publisher,body:'Actual original routine handover remains due until its recipient acknowledges',sources:[{kind:'staff_task',id}],recipientIds:[worker.userId]});await seedInboxEvent(db,{key:key(),companyId:company,sourceType:'post',sourceId:post.id,sourceVersion:1,category:'work',preview:'Actual retained routine handover delivery',recipientIds:[receiver.userId]});const waiting=await rawWorkObservation('work-routines');
 expect(waiting.collaboration.outstanding).toBe(before+2);expect((await rawWorkObservation('work-social')).collaboration.outstanding).toBe(socialBefore);const acknowledgement=key();await seedAck(post.id,receiver.userId,1,acknowledgement);expect((await handoverAcknowledgement(db,receiver,post.id)).acknowledged).toBe(true);expect((await rawWorkObservation('work-routines')).collaboration.outstanding).toBe(before+1);const notices=(await db.prepare("SELECT delivery.id FROM inbox_deliveries delivery JOIN inbox_events event ON event.id=delivery.event_id AND event.company_id=delivery.company_id WHERE event.company_id=? AND event.source_type='post' AND event.source_id=? AND delivery.user_id=? AND delivery.read_at IS NULL").bind(company,post.id,worker.userId).all<{id:string}>()).results;expect(notices).toHaveLength(1);await changeInboxStateNative(receiver,notices[0].id,{read:true});expect((await rawWorkObservation('work-routines')).collaboration.outstanding).toBe(before);expect((await handoverAcknowledgement(db,receiver,post.id)).acknowledged).toBe(true);expect(control.id).not.toBe(post.id);
});
