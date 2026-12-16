import {serviceTeamSchema} from '../../support/service-team-schema';
import {seedServiceTeam} from '../../support/helpers/service-team-seed';
import { beforeAll,beforeEach,expect,it,vi } from "vitest";
import { applyMigrations,env } from "../../support/runtime-env";
import { expenseFixture,expenseDb as db,key } from "../../support/helpers/expense-fixture";
import {employeeRequestSchema} from '@erpx/records-server/domain/employee-requests';
import {seedEmployeeRequestRow} from '../../support/helpers/engineering-service-hospitality-attachment-owners';
import {resolveFlow} from '@erpx/workflow-server/public/flow-routing';
import { workReports,workReportCsv } from "@erpx/work-projection-server/public/work-reports";
import { operationFromFlow } from "@erpx/platform-shared-ui/lib/operation-presentation";
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:env.H001_DB,files:env.H001_FILES}),runtimeEnv:async()=>env}));
let f:Awaited<ReturnType<typeof expenseFixture>>;
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);});
beforeEach(async()=>{f=await expenseFixture();});
function purchase(){return employeeRequestSchema.parse({kind:"purchase",title:"Laptop",description:"Replace the damaged workstation",location:"Office",branchId:f.branch,departmentId:f.department,currency:"THB",items:[{description:"Laptop",quantity:"1",estimatedCost:"100"}]});}
it("keeps a legacy approved expense business status while awaiting GL posting, without new decisions",async()=>{
 const id=await f.claim();await db.prepare("UPDATE finance_expenses SET workflow_version=1,status='approved',workflow_stage='draft' WHERE id=?").bind(id).run();
 const flow=await resolveFlow(db,f.owner,"expense",id);
 expect(flow.state).toBe("approved");expect(flow.current?.key).toBe("gl_posting");expect(operationFromFlow(flow).actionKind).toBe("work");
 expect((await db.prepare("SELECT COUNT(*) count FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id WHERE i.record_id=?").bind(id).first<{count:number}>())?.count).toBe(0);
});
it("aggregates and paginates over 150 accessible records, with the same scoped CSV and hidden records excluded",async()=>{
 const input=purchase(),command=key();
 const saved=await seedEmployeeRequestRow(db,`request-${command}`,{companyId:f.company,kind:input.kind,category:'purchasing',title:input.title,description:input.description,location:input.location,branchId:input.branchId,departmentId:input.departmentId,currency:input.currency,items:input.items,requesterUserId:f.claimant.userId,createdBy:f.claimant.userId});
 await db.prepare(`INSERT INTO employee_requests SELECT (jsonb_populate_record(NULL::employee_requests,to_jsonb(r)||jsonb_build_object('id',r.id||'-copy-'||n))).* FROM employee_requests r CROSS JOIN generate_series(1,150) n WHERE r.id=?`).bind(saved.id).run();
 const first=await workReports(f.claimant,{mode:"drafts",type:"purchase"});
 expect(first.total).toBe(151);expect(first.rows).toHaveLength(50);expect(first.allRows).toEqual([]);
 const last=await workReports(f.claimant,{mode:"drafts",type:"purchase",page:4},true);
 expect(last.rows).toHaveLength(1);expect(last.allRows).toHaveLength(151);
 expect(new Set([...first.rows,...last.rows].map(r=>r.id)).size).toBe(51);
 expect(workReportCsv(last.allRows).split("\r\n")).toHaveLength(152);
 const unrelated=await f.member("report-outsider","employee",1,f.department);
 const hidden=await workReports(unrelated,{mode:"drafts",type:"purchase"},true);expect(hidden.total).toBe(0);expect(hidden.allRows).toEqual([]);expect(hidden.options.requesters).toEqual([]);
 const csv=workReportCsv([{...last.rows[0],title:"=HYPERLINK(\"https://example.invalid\")"}]);expect(csv).toContain("'=HYPERLINK");
},120000);

it("previews service coverage with seeded owner eligibility without publishing a revision",async()=>{
 const input=serviceTeamSchema.parse({name:"Test service coverage",members:[{userId:f.it.userId,responsibility:"lead"}],coverage:[{category:"it",scopeKind:"holding",scopeNodeId:f.company}]});
 const before=await db.prepare("SELECT COUNT(*) count FROM service_team_revisions WHERE company_id=?").bind(f.company).first();
 const seeded=await seedServiceTeam(f.company,f.owner.userId,input,`team-${key()}`);
 expect(seeded.version).toBe(1);
 expect(await db.prepare("SELECT COUNT(*) count FROM service_team_revisions WHERE company_id=?").bind(f.company).first()).not.toEqual(before);
 const saved=await db.prepare("SELECT name,version FROM service_teams WHERE id=? AND company_id=?").bind(seeded.id,f.company).first<{name:string;version:number}>();
 expect(saved).toEqual({name:input.name,version:1});
});
