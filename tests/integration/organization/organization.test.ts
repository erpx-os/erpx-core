import { organizationChangeWork, organizationChangeNotificationTarget } from "@erpx/organization-server/public/organization-work";
import { listStaffNotifications } from "@erpx/collaboration-server/public/staff-notifications";
import { afterEach,beforeAll,beforeEach,expect,it,vi } from "vitest";
import { env,applyMigrations } from "../../support/runtime-env";
import { expenseFixture,expenseDb as db,key } from "../../support/helpers/expense-fixture";
import {organizationOverview,positionSchema,organizationNodeChangeSchema,previewOrganizationNodeChange,saveOrganizationNodeChange,decideOrganizationNodeChange} from '@erpx/organization-server/public/organization';
import {installStaffLevels} from '../../support/helpers/organization-levels';
import {savePosition} from '../../support/helpers/organization-positions';
import {organizationGuard} from '@erpx/organization-server/public/organization-graph-guard';
import { directoryUpdateSchema,saveDirectoryPerson,setDirectoryStatus } from "@erpx/people-payroll-server/public/people-directory";
import { grantPersonAccess,revokePersonAccess } from "@erpx/identity-access-server/public/account-access";
import { companyBusinessAcceptance, companyBusinessAcceptanceWork, submitCompanyBusinessAcceptance, decideCompanyBusinessAcceptance, revokeCompanyBusinessAcceptance } from "@erpx/organization-server/public/company-business-acceptance";
import {commitWorkflowCommand} from "../../support/helpers/native-workflow-commit";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { attachmentBindingState, enableAttachmentV2ForTest, seedAttachmentSet } from "../../support/helpers/attachment-v2";
import { localSeedLevels } from "../../../fixtures/organization/builders/local-seed-levels";
import {packageGrantStore,readCompanyPackageGrants} from "@erpx/commercial-server/public/package-grants";
import {getPerson,peopleSummary} from "@erpx/people-payroll-server/public/people-payroll";
import {requirePeopleCurrentAuthority} from "@erpx/people-payroll-server/public/people-purchases";
import {checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-boundary-client";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import {nativePeoplePayrollReadAll} from "../../../modules/people-payroll/server/src/adapters/native-people-payroll-read";
import {changeAppointment} from '@erpx/organization-server/public/department-authority';
import {assertion} from '@erpx/workflow-server/public/command-assertions';
import {nativeOrgStatement} from '../../../modules/organization/server/src/adapters/native-organization-owner-write';
import {nativeOrganizationChangeNotice} from '../../../modules/organization/server/src/adapters/native-organization-change-notice';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:db,files:env.H001_FILES}),runtimeEnv:async()=>env}));
/** Test-only oracle for the retired `organization.node-change.cancel` writer.
 * The production route is native-only; this keeps the TS behavioral assertions
 * without a reachable production TypeScript writer. */
type CancelDb = Parameters<typeof commitWorkflowCommand>[0];
async function cancelNodeChangeOracle(db: CancelDb,actor:WorkContext,id:string,expectedVersion:number,key:string){
  const current=await db.prepare('SELECT requested_by,state FROM organization_node_changes WHERE id=? AND company_id=?').bind(id,actor.companyId).first<{requested_by:string;state:string}>();
  if(!current)throw new ApiError(404,'ORGANIZATION_CHANGE_NOT_FOUND','Organization change not found.');
  if(current.requested_by!==actor.userId)throw new ApiError(403,'CHANGE_OWNER_REQUIRED','Only the requester can cancel this organization change.');
  if(!['draft','submitted','rejected'].includes(current.state))throw new ApiError(409,'CHANGE_LOCKED','This organization change can no longer be cancelled.');
  const version=expectedVersion+1,input={expectedVersion},now=Date.now();
  return commitWorkflowCommand(db,actor,key,'organization.node-change.cancel',input,id,version,{id,version,state:'cancelled'},[
    assertion(db,key,'change-version',`EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND state IN ('draft','submitted','rejected'))`,[id,actor.companyId,expectedVersion]),
    await nativeOrgStatement(db,actor.companyId,'change_cancel',[version,now,id,actor.companyId],key,now),
    await nativeOrgStatement(db,actor.companyId,'change_event_insert',[`org-change-event-${key}`,id,actor.companyId,'cancelled',actor.userId,version,JSON.stringify(input),now],key,now),
    await nativeOrganizationChangeNotice(db,actor,id,key,'cancelled'),
  ]);
}
let f:Awaited<ReturnType<typeof expenseFixture>>,ceo:string,staffPosition:string,hr:WorkContext;
const level=(n:number)=>`org-level-${f.company}-${n}`;
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);await applyMigrations(env.CONTROL_DB,env.CONTROL_TEST_MIGRATIONS);enableAttachmentV2ForTest();});
afterEach(()=>vi.unstubAllEnvs());
async function purchasePeople(packageId='people',state:'active'|'draining'='active',endsAt:number|null=null){const store=packageGrantStore(db,{authorize:async(_tx,company)=>{if(company!==f.company)throw Error('FICTIONAL_PEOPLE_PROVIDER_SCOPE');return {userId:'isolated-people-core-provider'};},obligations:async()=>{throw Error('No inactive cutover witness');}}),previous=(await readCompanyPackageGrants(db,f.company)).find(row=>row.packageId===packageId);return store.apply({expectedVersion:previous?.version??0,idempotencyKey:key(),grant:{companyId:f.company,packageId,packageVersion:1,state,startsAt:0,endsAt,version:(previous?.version??0)+1,reason:'Reviewed isolated People owner purchase',evidence:'test:people-directory-owner'}});}
type ReferenceRow={id:string;name:string;engagement_id:string;company_id:string;branch_id:string|null;department_id:string|null;job_title:string};
async function referenceRows(actor:WorkContext,kind:"worker"|"learner"){
 const mode=await peoplePackageEnforcementMode();
 await checkPurchasedCapability(db,mode,{companyId:actor.companyId,capability:kind==="worker"?"people.worker-reference":"people.learner-reference",purpose:"history"});
 if(mode!=="disabled")await requirePeopleCurrentAuthority(db,actor,`people-reference:${key()}`,"records.read");
 return (await nativePeoplePayrollReadAll<ReferenceRow>("people_payroll_rd_people_reference_rows",[actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId],db)).results;
}
beforeEach(async()=>{
  f=await expenseFixture(false);hr=await f.member("hr","hr_admin");
  await installStaffLevels(db,f.owner,key());
  ceo=String((await savePosition(db,f.owner,null,positionSchema.parse({title:"CEO",branchId:null,departmentId:null,levelId:level(1),reportsToPositionId:null,isCeo:true,expectedVersion:0,reason:"Set up leadership"}),key())).id);
  staffPosition=String((await savePosition(db,hr,null,positionSchema.parse({title:"Operations staff",branchId:f.branch,departmentId:f.department,levelId:level(6),reportsToPositionId:ceo,expectedVersion:0,reason:"Set up staff position"}),key())).id);
  await db.prepare("UPDATE hr_engagements SET position_id=?,level_id=? WHERE person_id=?").bind(ceo,level(1),`person-${f.owner.userId}`).run();
});
it("prepares fresh local position levels while retaining a custom numbered level and repeated seed identity",async()=>{
  const fresh=`local-fresh-${key()}`,freshPosition=`local-fresh-position-${key()}`,freshLevels=await localSeedLevels(db,fresh,3);
  expect([...freshLevels.values()]).toEqual([1,2,3,4,5,6].map(number=>`org-level-${fresh}-${number}`));
  await db.prepare("INSERT INTO organization_positions(id,company_id,title,level_id,created_by,created_at,updated_at) VALUES(?,?,'Freshly seeded staff',?,'fixture',3,3)").bind(freshPosition,fresh,freshLevels.get(6)!).run();
  expect(await db.prepare("SELECT level_id FROM organization_positions WHERE id=?").bind(freshPosition).first()).toEqual({level_id:`org-level-${fresh}-6`});
  const company=`local-seed-${key()}`,custom=`custom-staff-${key()}`,position=`local-position-${key()}`;
  await db.prepare("INSERT INTO staff_levels(id,company_id,code,name,rank,level_number,active,version,created_at,updated_at) VALUES(?,?,'CUSTOM_STAFF','Reviewed custom staff',900,6,1,7,1,2)").bind(custom,company).run();
  const levels=await localSeedLevels(db,company,3);
  expect(levels.get(6)).toBe(custom);expect(levels.size).toBe(6);
  await db.prepare("INSERT INTO organization_positions(id,company_id,title,level_id,created_by,created_at,updated_at) VALUES(?,?,'Seeded staff',?,'fixture',3,3)").bind(position,company,levels.get(6)!).run();
  expect(await db.prepare("SELECT level_id FROM organization_positions WHERE id=?").bind(position).first()).toEqual({level_id:custom});
  expect(await db.prepare("SELECT name,rank,version,updated_at FROM staff_levels WHERE id=?").bind(custom).first()).toEqual({name:'Reviewed custom staff',rank:900,version:7,updated_at:2});
  expect([...await localSeedLevels(db,company,4)]).toEqual([...levels]);
  expect(Number((await db.prepare("SELECT count(*) n FROM staff_levels WHERE company_id=?").bind(company).first<{n:number}>())?.n)).toBe(6);
});
function draft(extra:Record<string,unknown>={}) {return directoryUpdateSchema.parse({legalName:"New staff",email:`${key()}@example.test`,countryCode:"TH",branchId:f.branch,departmentId:f.department,jobTitle:"Operations staff",workerType:"employee",employmentType:"salaried",startDate:"2026-01-01",currency:"THB",expectedVersion:1,...extra});}
it('People core requires its full directory purchase and preserves Projects and Learning included reference facts',async()=>{
 await changeAppointment(db,f.owner,{kind:'hr',departmentId:null,positionId:null,personId:`person-${hr.userId}`,expectedVersion:0,reason:'Appoint the actual Company HR owner for private People readers'},key());
 const input=draft(),command=key();vi.stubEnv('ERPX_PEOPLE_PACKAGE_ENFORCEMENT','enforced');await expect(saveDirectoryPerson(hr,null,input,command)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});await expect(getPerson(hr,`person-${f.claimant.userId}`)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});
 await purchasePeople('projects');const workers=await referenceRows(hr,'worker');expect(workers.some(row=>row.id===`person-${f.claimant.userId}`)).toBe(true);expect(workers.every(row=>!('email'in row)&&!('phone'in row)&&!('base_amount_minor'in row))).toBe(true);await expect(referenceRows(hr,'learner')).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});await purchasePeople('learn');expect((await referenceRows(hr,'learner')).map(row=>row.id)).toEqual(workers.map(row=>row.id));
 vi.stubEnv('ERPX_PEOPLE_PACKAGE_ENFORCEMENT','shadow');const observation=vi.spyOn(console,'info').mockImplementation(()=>{});try{expect((await saveDirectoryPerson(hr,null,input,command)).id).toBe(`person-${command}`);expect(observation.mock.calls.some(args=>String(args[0]).includes('commercial.purchase.shadow'))).toBe(true);}finally{observation.mockRestore();}
 vi.stubEnv('ERPX_PEOPLE_PACKAGE_ENFORCEMENT','enforced');await purchasePeople();const original=await saveDirectoryPerson(hr,null,input,command);expect(original.id).toBe(`person-${command}`);await purchasePeople('people','draining');expect(await saveDirectoryPerson(hr,null,input,command)).toEqual(original);await expect(saveDirectoryPerson(hr,original.id,{...input,legalName:'Changed while draining',expectedVersion:1},key())).rejects.toMatchObject({code:'PACKAGE_DRAINING'});expect((await getPerson(hr,original.id)).person.id).toBe(original.id);expect((await peopleSummary(f.owner)).payrollRuns).toBe(0);
 await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(hr.assignmentId).run();await expect(getPerson(hr,original.id)).rejects.toMatchObject({code:'PEOPLE_ACCESS_CHANGED'});await expect(referenceRows(hr,'worker')).rejects.toMatchObject({code:'PEOPLE_ACCESS_CHANGED'});
});
it.each(['source','authority','expiry'] as const)('People core rolls deferred %s changes back with original record, placement, receipt, audit and outbox',async(change)=>{
 const input=draft(),command=key(),id=`person-${command}`,fn=`people_core_${key().replaceAll('-','')}`;await purchasePeople('people','active',change==='expiry'?Date.now()+1300:null);vi.stubEnv('ERPX_PEOPLE_PACKAGE_ENFORCEMENT','enforced');const original=await db.prepare('SELECT revoked_at,version FROM assignments WHERE id=?').bind(hr.assignmentId).first();
 const effect=change==='source'?`UPDATE hr_people SET company_id='foreign-${key()}' WHERE id='${id}'`:change==='authority'?`UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${hr.assignmentId}'`:'PERFORM pg_sleep(1.4)';await db.exec(`CREATE FUNCTION ${fn}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN ${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fn} AFTER INSERT ON audit_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fn}()`);
 try{await expect(saveDirectoryPerson(hr,null,input,command)).rejects.toMatchObject({code:change==='source'?'PEOPLE_SOURCE_CHANGED':change==='authority'?'PEOPLE_ACCESS_CHANGED':'PACKAGE_CAPABILITY_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${fn} ON audit_events;DROP FUNCTION ${fn}()`);}
 expect(await db.prepare('SELECT revoked_at,version FROM assignments WHERE id=?').bind(hr.assignmentId).first()).toEqual(original);expect(await db.prepare('SELECT 1 FROM hr_people WHERE id=?').bind(id).first()).toBeNull();expect(await db.prepare('SELECT 1 FROM hr_engagements WHERE id=?').bind(`eng-${command}`).first()).toBeNull();for(const table of ['command_receipts','audit_events','outbox_events'])expect(await db.prepare(`SELECT 1 FROM ${table} WHERE command_id=?`).bind(command).first()).toBeNull();expect(await db.prepare('SELECT 1 FROM staff_organization_history WHERE command_id=?').bind(command).first()).toBeNull();
});
it("keeps legacy ranks unmapped and installs one explicit six-level catalog",async()=>{
  await installStaffLevels(db,hr,key());
  const data=await organizationOverview(db,hr);
  expect(data.levels.map(l=>l.level_number)).toEqual([1,2,3,4,5,6]);
  expect(data.people.find(p=>p.user_id===f.claimant.userId)?.issues).toContain("Assign one of the six staff levels.");
  expect(await db.prepare("SELECT rank,level_number FROM staff_levels WHERE id=?").bind(`${f.company}-level-10`).first()).toEqual({rank:10,level_number:null});
});
it("preserves incomplete onboarding and requires manager and numbered level for activation",async()=>{
  const input=draft();const result=await saveDirectoryPerson(hr,null,input,key());
  await expect(setDirectoryStatus(hr,result.id,{status:"active",expectedVersion:1},key())).rejects.toMatchObject({code:"STAFF_ORGANIZATION_INCOMPLETE"});
  await saveDirectoryPerson(hr,result.id,{...input,levelId:level(6),positionId:staffPosition,managerPersonId:`person-${f.owner.userId}`,reason:"Complete staff reporting"},key());
  await setDirectoryStatus(hr,result.id,{status:"active",expectedVersion:2},key());
  const person=(await organizationOverview(db,hr)).people.find(p=>p.person_id===result.id)!;
  expect(person.status).toBe("active");expect(person.level_number).toBe(6);expect(person.issues).toEqual([]);
  expect((await db.prepare("SELECT id FROM staff_organization_history WHERE engagement_id=?").bind(person.engagement_id).all()).results).toHaveLength(2);
});
it("updates only the selected engagement and rejects stale or mismatched engagement inputs",async()=>{
  const input=draft(),created=await saveDirectoryPerson(hr,null,input,key());
  const first=String((await db.prepare("SELECT id FROM hr_engagements WHERE person_id=?").bind(created.id).first<{id:string}>())!.id),second=`eng-${key()}`;
  await db.prepare("INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,job_title,worker_type,employment_type,start_date,status,currency,created_by,created_at,updated_at) SELECT ?,person_id,company_id,branch_id,department_id,'Newer engagement',worker_type,employment_type,'2026-09-01',status,currency,created_by,created_at,updated_at FROM hr_engagements WHERE id=?").bind(second,first).run();
  const selected={...input,engagementId:first,expectedEngagementVersion:1,jobTitle:"Selected engagement updated"};
  const command=key();await saveDirectoryPerson(hr,created.id,selected,command);await saveDirectoryPerson(hr,created.id,selected,command);
  expect(await db.prepare("SELECT job_title,version FROM hr_engagements WHERE id=?").bind(first).first()).toEqual({job_title:selected.jobTitle,version:2});
  expect(await db.prepare("SELECT job_title,version FROM hr_engagements WHERE id=?").bind(second).first()).toEqual({job_title:"Newer engagement",version:1});
  await expect(saveDirectoryPerson(hr,created.id,{...selected,expectedVersion:2},key())).rejects.toMatchObject({status:409});
  const other=await saveDirectoryPerson(hr,null,draft(),key());
  await expect(saveDirectoryPerson(hr,other.id,{...selected,expectedVersion:1},key())).rejects.toMatchObject({code:"PERSON_NOT_FOUND"});
  const scoped={...hr,branchId:"unrelated-branch",assignmentScope:"branch" as const};
  await expect(saveDirectoryPerson(scoped,created.id,{...selected,expectedVersion:2,expectedEngagementVersion:2},key())).rejects.toMatchObject({code:"PERSON_NOT_FOUND"});
});
it("allows the explicit CEO exception and rejects self or junior reporting managers",async()=>{
  const input=draft({positionId:ceo,levelId:level(1)}),result=await saveDirectoryPerson(hr,null,input,key());
  await setDirectoryStatus(hr,result.id,{status:"active",expectedVersion:1},key());
  await expect(saveDirectoryPerson(hr,result.id,{...input,expectedVersion:2,positionId:staffPosition,levelId:level(6),managerPersonId:result.id},key())).rejects.toMatchObject({code:"STAFF_ORGANIZATION_INCOMPLETE"});
  await expect(saveDirectoryPerson(hr,result.id,{...input,expectedVersion:2,positionId:staffPosition,levelId:level(1),managerPersonId:`person-${f.owner.userId}`},key())).rejects.toMatchObject({code:"STAFF_ORGANIZATION_INCOMPLETE"});
});
it("routes HR grants through fresh MFA and review while preventing self changes and broader scope",async()=>{
  await expect(grantPersonAccess(hr,`person-${f.claimant.userId}`,{role:"treasury",scope:"department",expiresAt:"2027-01-01"},key())).rejects.toMatchObject({code:"FRESH_MFA_REQUIRED"});
  await expect(grantPersonAccess(hr,`person-${hr.userId}`,{role:"finance_approver",scope:"holding",expiresAt:"2027-01-01"},key())).rejects.toMatchObject({code:"SELF_ACCESS_CHANGE"});
  const scoped={...hr,assignmentScope:"department" as const,branchId:f.branch,departmentId:f.department};
  await expect(grantPersonAccess(scoped,`person-${f.claimant.userId}`,{role:"treasury",scope:"holding",expiresAt:"2027-01-01"},key())).rejects.toMatchObject({code:"GRANT_SCOPE_FORBIDDEN"});
  await expect(revokePersonAccess(hr,`person-${f.owner.userId}`,f.owner.assignmentId,key())).rejects.toMatchObject({code:"FRESH_MFA_REQUIRED"});
});
it("rejects a stale organization snapshot in the committing transaction",async()=>{
  const command=key(),guard=await organizationGuard(db,f.company,command);
  await db.prepare("UPDATE hr_engagements SET manager_person_id=? WHERE person_id=?").bind(`person-${f.owner.userId}`,`person-${f.claimant.userId}`).run();
  await expect(commitWorkflowCommand(db,hr,command,"organization.test",{},f.company,1,{id:f.company},[guard])).rejects.toMatchObject({status:409});
  // The complete People row remains protected on current schemas too; the
  // historical GPO fixture has no work-contact columns to project by name.
  const contactCommand=key(),contactGuard=await organizationGuard(db,f.company,contactCommand);
  await db.prepare("UPDATE hr_people SET work_email=? WHERE company_id=? AND user_id=?").bind(`${key()}@example.test`,f.company,f.claimant.userId).run();
  await expect(commitWorkflowCommand(db,hr,contactCommand,"organization.test",{},f.company,1,{id:f.company},[contactGuard])).rejects.toMatchObject({status:409});
});
it("applies independently reviewed branch and department changes with safe suspension and immutable history",async()=>{
  const reviewer=await f.member("organization-reviewer","hr_admin");
  const branchInput=organizationNodeChangeSchema.parse({action:"create",kind:"branch",slug:`north-${key().slice(0,8)}`,displayName:"Northern branch",branchId:null,targetNodeId:null,expectedNodeVersion:null,expectedVersion:0,reason:"Open the approved northern operation"});
  const proposal=await saveOrganizationNodeChange(db,f.owner,null,branchInput,key(),true);
  await expect(decideOrganizationNodeChange(db,f.owner,proposal.id,{expectedVersion:1,decision:"approve",reason:"Self review"},key())).rejects.toMatchObject({code:"INDEPENDENT_REVIEW_REQUIRED"});
  await expect(decideOrganizationNodeChange(db,{...reviewer,assignmentScope:"branch",branchId:f.branch},proposal.id,{expectedVersion:1,decision:"approve",reason:"Scoped reviewer"},key())).rejects.toMatchObject({code:"COMPANY_AUTHORITY_REQUIRED"});
  const linkedIdentity={...reviewer,iam:{roleRevision:1,identityVersion:1,permissions:["organization.manage"],grantablePermissions:[],principalId:"linked-person",personId:null,personUserIds:[f.owner.userId,reviewer.userId],freshUntil:null}};
  expect((await organizationOverview(db,linkedIdentity)).nodeChanges.find(c=>c.id===proposal.id)?.canReview).toBe(false);
  expect((await organizationOverview(db,reviewer)).nodeChanges.find(c=>c.id===proposal.id)?.canReview).toBe(true);
  await expect(decideOrganizationNodeChange(db,linkedIdentity,proposal.id,{expectedVersion:1,decision:"approve",reason:"Same person with linked account"},key())).rejects.toMatchObject({code:"INDEPENDENT_REVIEW_REQUIRED"});
  const approved=await decideOrganizationNodeChange(db,reviewer,proposal.id,{expectedVersion:1,decision:"approve",reason:"Capacity and authority reviewed"},key());
  const branch=await db.prepare("SELECT * FROM organization_nodes WHERE id=?").bind(approved.nodeId).first<{id:string;display_name:string;status:string;hierarchy_revision:number}>();
  expect(branch).toMatchObject({display_name:"Northern branch",status:"active",hierarchy_revision:1});
  expect(await db.prepare("SELECT name FROM messaging_rooms WHERE organization_node_id=?").bind(branch!.id).first()).toEqual({name:"Northern branch"});

  const department=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"create",kind:"department",slug:"service-team",displayName:"Service",branchId:branch!.id,targetNodeId:null,expectedNodeVersion:null,expectedVersion:0,reason:"Create the reviewed service team"}),key(),true);
  await decideOrganizationNodeChange(db,reviewer,department.id,{expectedVersion:1,decision:"approve",reason:"Team placement reviewed"},key());
  const movable=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"create",kind:"department",slug:`movable-${key().slice(0,8)}`,displayName:"Movable team",branchId:f.branch,targetNodeId:null,expectedNodeVersion:null,expectedVersion:0,reason:"Create a team for relocation"}),key(),true);
  const movableApplied=await decideOrganizationNodeChange(db,reviewer,movable.id,{expectedVersion:1,decision:"approve",reason:"Relocation target reviewed"},key());
  await db.batch([
    db.prepare("UPDATE hr_engagements SET branch_id=?,department_id=?,position_id=? WHERE person_id=? AND company_id=?").bind(f.branch,movableApplied.nodeId,staffPosition,`person-${f.claimant.userId}`,f.company),
    db.prepare("INSERT INTO employees(id,user_id,company_id,branch_id,department_id,display_name,created_at) VALUES(?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET branch_id=excluded.branch_id,department_id=excluded.department_id").bind(`employee-${f.claimant.userId}`,f.claimant.userId,f.company,f.branch,movableApplied.nodeId,"Claimant",Date.now()),
    db.prepare("UPDATE organization_positions SET branch_id=?,department_id=? WHERE id=? AND company_id=?").bind(f.branch,movableApplied.nodeId,staffPosition,f.company),
    db.prepare("INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,scope_kind,scope_node_id,parent_id,source) VALUES(?,?,?,'[]',?,?,0,9999999999999,'department',?,NULL,'manual')").bind(`department-grant-${key()}`,f.claimant.userId,"hr_admin",f.company,f.branch,movableApplied.nodeId),
  ]);
  const relocation=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"relocate",kind:"department",slug:null,displayName:"Movable team",branchId:branch!.id,targetNodeId:movableApplied.nodeId,expectedNodeVersion:1,expectedVersion:0,reason:"Move the team to its operating branch"}),key(),true);
  const relocationApplied=await decideOrganizationNodeChange(db,reviewer,relocation.id,{expectedVersion:1,decision:"approve",reason:"Staff, positions and scoped access moved together"},key());
  const relocatedNodeId=String(relocationApplied.nodeId);
  expect(relocatedNodeId).not.toBe(movableApplied.nodeId);
  expect(await db.prepare("SELECT branch_id,parent_id,status FROM organization_nodes WHERE id=?").bind(movableApplied.nodeId).first()).toEqual({branch_id:f.branch,parent_id:f.branch,status:"archived"});
  expect(await db.prepare("SELECT branch_id,parent_id,status FROM organization_nodes WHERE id=?").bind(relocatedNodeId).first()).toEqual({branch_id:branch!.id,parent_id:branch!.id,status:"active"});
  expect(await db.prepare("SELECT branch_id,department_id FROM hr_engagements WHERE person_id=?").bind(`person-${f.claimant.userId}`).first()).toEqual({branch_id:branch!.id,department_id:relocatedNodeId});
  expect(await db.prepare("SELECT branch_id,department_id FROM employees WHERE user_id=?").bind(f.claimant.userId).first()).toEqual({branch_id:branch!.id,department_id:relocatedNodeId});
  expect(await db.prepare("SELECT branch_id,department_id FROM organization_positions WHERE id=?").bind(staffPosition).first()).toEqual({branch_id:branch!.id,department_id:relocatedNodeId});
  expect(await db.prepare("SELECT branch_id FROM assignments WHERE scope_kind='department' AND scope_node_id=?").bind(relocatedNodeId).first()).toEqual({branch_id:branch!.id});
  const empty=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"create",kind:"department",slug:`archive-${key().slice(0,8)}`,displayName:"Archive candidate",branchId:branch!.id,targetNodeId:null,expectedNodeVersion:null,expectedVersion:0,reason:"Retire an unused team"}),key(),true);
  const emptyApplied=await decideOrganizationNodeChange(db,reviewer,empty.id,{expectedVersion:1,decision:"approve",reason:"No active dependencies remain"},key());
  const archive=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"archive",kind:"department",slug:null,displayName:"Archive candidate",branchId:branch!.id,targetNodeId:emptyApplied.nodeId,expectedNodeVersion:1,expectedVersion:0,reason:"Retire the unused team with history retained"}),key(),true);
  await decideOrganizationNodeChange(db,reviewer,archive.id,{expectedVersion:1,decision:"approve",reason:"Archive evidence reviewed"},key());
  expect(await db.prepare("SELECT status FROM organization_nodes WHERE id=?").bind(emptyApplied.nodeId).first("status")).toBe("archived");
  const restore=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"reactivate",kind:"department",slug:null,displayName:"Archive candidate",branchId:branch!.id,targetNodeId:emptyApplied.nodeId,expectedNodeVersion:2,expectedVersion:0,reason:"Reopen the retained team"}),key(),true);
  await decideOrganizationNodeChange(db,reviewer,restore.id,{expectedVersion:1,decision:"approve",reason:"Reactivation evidence reviewed"},key());
  expect(await db.prepare("SELECT status FROM organization_nodes WHERE id=?").bind(emptyApplied.nodeId).first("status")).toBe("active");
  const suspend=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"suspend",kind:"branch",slug:null,displayName:"Northern branch",branchId:null,targetNodeId:branch!.id,expectedNodeVersion:1,expectedVersion:0,reason:"Close the branch after relocation"}),key(),true);
  await expect(decideOrganizationNodeChange(db,reviewer,suspend.id,{expectedVersion:1,decision:"approve",reason:"Closure evidence reviewed"},key())).rejects.toMatchObject({code:"ORGANIZATION_NODE_IN_USE"});
  expect((await db.prepare("SELECT state FROM organization_node_changes WHERE id=?").bind(suspend.id).first<{state:string}>())?.state).toBe("submitted");
  const events=(await db.prepare("SELECT action FROM organization_node_change_events WHERE change_id=? ORDER BY created_at,id").bind(proposal.id).all<{action:string}>()).results;
  expect(events.map(event=>event.action)).toEqual(["submitted","applied"]);
  const applied=(await organizationOverview(db,reviewer,{changeState:"applied",changeQuery:"Northern branch"})).nodeChanges;
  expect(applied).toHaveLength(1);
  expect(applied[0].events?.map(event=>event.action)).toEqual(["submitted","applied"]);
  expect(applied[0].events?.at(-1)?.reason).toBe("Capacity and authority reviewed");
  await expect(db.prepare("UPDATE organization_node_change_events SET action='rejected' WHERE change_id=?").bind(proposal.id).run()).rejects.toThrow("IMMUTABLE_ORGANIZATION_NODE_CHANGE_EVENT");
});
it("previews department relocation impact and rejects changed people or positions before applying",async()=>{
  const destinationBranch=`relocation-destination-${key()}`;
  const sourceDepartment=`relocation-source-${key()}`;
  const secondPosition=`relocation-position-${key()}`;
  const scopedAssignment=`relocation-assignment-${key()}`;
  await db.batch([
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'branch',?,'Destination',?,?,?)")
      .bind(destinationBranch,`destination-${key()}`,f.company,f.company,destinationBranch),
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'department',?,'Relocating team',?,?,?)")
      .bind(sourceDepartment,`relocating-${key()}`,f.branch,f.company,f.branch),
    db.prepare("UPDATE hr_engagements SET department_id=? WHERE company_id=? AND person_id=ANY(?::text[])")
      .bind(sourceDepartment,f.company,`{person-${f.claimant.userId},person-${f.head.userId}}`),
    db.prepare("UPDATE organization_positions SET department_id=? WHERE id=? AND company_id=?")
      .bind(sourceDepartment,staffPosition,f.company),
    db.prepare(`INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,reports_to_position_id,created_by,created_at,updated_at)
      VALUES(?,?,?,?,'Service coordinator',?,?,'fixture',1,1)`)
      .bind(secondPosition,f.company,f.branch,sourceDepartment,level(6),ceo),
    db.prepare(`INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,scope_kind,scope_node_id)
      VALUES(?,?,'people_manager','[]',?,?,0,9999999999999,'department',?)`)
      .bind(scopedAssignment,f.manager.userId,f.company,f.branch,sourceDepartment),
  ]);
  const input=organizationNodeChangeSchema.parse({
    action:"relocate",kind:"department",targetNodeId:sourceDepartment,
    displayName:"Relocating team",branchId:destinationBranch,
    expectedNodeVersion:1,expectedVersion:0,reason:"Move the team and its positions to the destination branch",
  });
  const preview=await previewOrganizationNodeChange(db,f.owner,input);
  expect(preview).toMatchObject({
    sourceBranchId:f.branch,destinationBranchId:destinationBranch,
    impact:{child_nodes:0,staff:2,positions:2,assignments:1,warehouses:0},
  });
  expect(preview.previewSnapshot).toMatch(/^[a-f0-9]{64}$/);

  await db.prepare("UPDATE hr_engagements SET version=version+1 WHERE company_id=? AND person_id=?")
    .bind(f.company,`person-${f.claimant.userId}`).run();
  const staleSubmissionKey=key();
  await expect(saveOrganizationNodeChange(db,f.owner,null,{...input,previewSnapshot:preview.previewSnapshot},staleSubmissionKey,true))
    .rejects.toMatchObject({code:"ORGANIZATION_RELOCATION_CHANGED",status:409});
  expect(await db.prepare("SELECT 1 FROM organization_node_changes WHERE id=?")
    .bind(`org-change-${staleSubmissionKey}`).first()).toBeNull();

  const fresh=await previewOrganizationNodeChange(db,f.owner,input);
  expect(fresh.previewSnapshot).not.toBe(preview.previewSnapshot);
  const submitted=await saveOrganizationNodeChange(db,f.owner,null,{...input,previewSnapshot:fresh.previewSnapshot},key(),true);
  await db.prepare("UPDATE organization_positions SET version=version+1 WHERE id=? AND company_id=?")
    .bind(secondPosition,f.company).run();
  await expect(decideOrganizationNodeChange(db,hr,submitted.id,{expectedVersion:submitted.version,decision:"approve",reason:"Approve the reviewed relocation"},key()))
    .rejects.toMatchObject({code:"ORGANIZATION_RELOCATION_CHANGED",status:409});
  expect(await db.prepare("SELECT state FROM organization_node_changes WHERE id=?")
    .bind(submitted.id).first()).toEqual({state:"submitted"});
  expect(await db.prepare("SELECT status,branch_id FROM organization_nodes WHERE id=?")
    .bind(sourceDepartment).first()).toEqual({status:"active",branch_id:f.branch});
  expect(await db.prepare("SELECT 1 FROM organization_nodes WHERE id=?")
    .bind(`org-node-${submitted.id}`).first()).toBeNull();
  expect(await db.prepare("SELECT department_id FROM hr_engagements WHERE person_id=? AND company_id=?")
    .bind(`person-${f.claimant.userId}`,f.company).first()).toEqual({department_id:sourceDepartment});
  expect(await db.prepare("SELECT department_id FROM organization_positions WHERE id=? AND company_id=?")
    .bind(secondPosition,f.company).first()).toEqual({department_id:sourceDepartment});
});
it("refuses department relocation when children or a destination URL code would be stranded",async()=>{
  const destinationBranch=`move-destination-${key()}`,sourceDepartment=`move-source-${key()}`;
  const child=`move-child-${key()}`,slug=`move-${key()}`;
  await db.batch([
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'branch',?,'New branch',?,?,?)")
      .bind(destinationBranch,destinationBranch,f.company,f.company,destinationBranch),
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'department',?,'Movable department',?,?,?)")
      .bind(sourceDepartment,slug,f.branch,f.company,f.branch),
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'team',?,'Child team',?,?,?)")
      .bind(child,child,sourceDepartment,f.company,f.branch),
  ]);
  const input=organizationNodeChangeSchema.parse({action:"relocate",kind:"department",targetNodeId:sourceDepartment,displayName:"Movable department",branchId:destinationBranch,expectedNodeVersion:1,expectedVersion:0,reason:"Review the department move"});
  await expect(previewOrganizationNodeChange(db,f.owner,input)).rejects.toMatchObject({code:"RELOCATION_HAS_CHILDREN"});
  await expect(saveOrganizationNodeChange(db,f.owner,null,input,key(),true)).rejects.toMatchObject({code:"RELOCATION_HAS_CHILDREN"});
  await db.prepare("UPDATE organization_nodes SET status='archived' WHERE id=?").bind(child).run();
  await db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'department',?,'Existing destination department',?,?,?)")
    .bind(`move-conflict-${key()}`,slug,destinationBranch,f.company,destinationBranch).run();
  await expect(previewOrganizationNodeChange(db,f.owner,input)).rejects.toMatchObject({code:"RELOCATION_SLUG_CONFLICT"});
  expect(await db.prepare("SELECT status,branch_id FROM organization_nodes WHERE id=?").bind(sourceDepartment).first()).toEqual({status:"active",branch_id:f.branch});
});
it("preserves department head authority and latest approval flow when relocation receives independent approval",async()=>{
  const destinationBranch=`authority-destination-${key()}`,sourceDepartment=`authority-source-${key()}`;
  const reviewer=await f.member("authority-relocation-reviewer","hr_admin");
  await db.batch([
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'branch',?,'Authority branch',?,?,?)")
      .bind(destinationBranch,destinationBranch,f.company,f.company,destinationBranch),
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'department',?,'Authority department',?,?,?)")
      .bind(sourceDepartment,sourceDepartment,f.branch,f.company,f.branch),
    db.prepare("INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) VALUES(?,'head',?,2,NULL,?,1)")
      .bind(f.company,sourceDepartment,`person-${f.claimant.userId}`),
    db.prepare("INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) VALUES(?,?,?,?,?,1)")
      .bind(sourceDepartment,f.company,`person-${f.claimant.userId}`,2,f.owner.userId),
    db.prepare("INSERT INTO department_flow_versions(id,company_id,department_id,version,steps_json,published_by,reason,command_id,created_at) VALUES(?,?,?,2,?::jsonb,?,?,?,1)")
      .bind(`source-flow-${key()}`,f.company,sourceDepartment,JSON.stringify([{kind:"person",personId:`person-${f.claimant.userId}`}]),f.owner.userId,"Published department route",`source-flow-command-${key()}`),
  ]);
  const input=organizationNodeChangeSchema.parse({action:"relocate",kind:"department",targetNodeId:sourceDepartment,displayName:"Authority department",branchId:destinationBranch,expectedNodeVersion:1,expectedVersion:0,reason:"Move the department and its approval route"});
  const preview=await previewOrganizationNodeChange(db,f.owner,input);
  const submitted=await saveOrganizationNodeChange(db,f.owner,null,{...input,previewSnapshot:preview.previewSnapshot},key(),true);
  const applied=await decideOrganizationNodeChange(db,reviewer,submitted.id,{expectedVersion:submitted.version,decision:"approve",reason:"Keep the current approval path"},key());
  const moved=String(applied.nodeId);
  expect(await db.prepare("SELECT version,person_id FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=?").bind(f.company,moved).first())
    .toEqual({version:1,person_id:`person-${f.claimant.userId}`});
  expect(await db.prepare("SELECT person_id,version FROM department_heads WHERE department_id=?").bind(moved).first())
    .toEqual({person_id:`person-${f.claimant.userId}`,version:1});
  const movedFlow=await db.prepare("SELECT version,steps_json FROM department_flow_versions WHERE department_id=?").bind(moved).first<{version:number;steps_json:string}>();
  expect(movedFlow?.version).toBe(1);
  expect(JSON.parse(movedFlow?.steps_json ?? "[]")).toEqual([{kind:"person",personId:`person-${f.claimant.userId}`}]);
  expect(await db.prepare("SELECT provenance,source_reference FROM authority_appointments WHERE company_id=? AND kind='head' AND scope_id=?").bind(f.company,moved).first())
    .toEqual({provenance:"explicit",source_reference:sourceDepartment});
});
it("does not resurrect a stale legacy head when an explicitly vacant department moves",async()=>{
  const destinationBranch=`vacant-destination-${key()}`,sourceDepartment=`vacant-source-${key()}`;
  const reviewer=await f.member("vacant-relocation-reviewer","hr_admin");
  await db.batch([
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'branch',?,'Vacant destination',?,?,?)")
      .bind(destinationBranch,destinationBranch,f.company,f.company,destinationBranch),
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'department',?,'Vacant department',?,?,?)")
      .bind(sourceDepartment,sourceDepartment,f.branch,f.company,f.branch),
    db.prepare("INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) VALUES(?,'head',?,2,NULL,NULL,1)")
      .bind(f.company,sourceDepartment),
    db.prepare("INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) VALUES(?,?,?,?,?,1)")
      .bind(sourceDepartment,f.company,`person-${f.claimant.userId}`,1,f.owner.userId),
  ]);
  const input=organizationNodeChangeSchema.parse({action:"relocate",kind:"department",targetNodeId:sourceDepartment,displayName:"Vacant department",branchId:destinationBranch,expectedNodeVersion:1,expectedVersion:0,reason:"Move an explicitly vacant department"});
  const preview=await previewOrganizationNodeChange(db,f.owner,input);
  await db.prepare("UPDATE authority_seats SET version=version+1 WHERE company_id=? AND kind='head' AND scope_id=?").bind(f.company,sourceDepartment).run();
  await expect(saveOrganizationNodeChange(db,f.owner,null,{...input,previewSnapshot:preview.previewSnapshot},key(),true))
    .rejects.toMatchObject({code:"ORGANIZATION_RELOCATION_CHANGED"});
  const fresh=await previewOrganizationNodeChange(db,f.owner,input);
  const submitted=await saveOrganizationNodeChange(db,f.owner,null,{...input,previewSnapshot:fresh.previewSnapshot},key(),true);
  const applied=await decideOrganizationNodeChange(db,reviewer,submitted.id,{expectedVersion:submitted.version,decision:"approve",reason:"Keep the head seat vacant"},key());
  const moved=String(applied.nodeId);
  expect(await db.prepare("SELECT version,person_id FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=?").bind(f.company,moved).first())
    .toEqual({version:1,person_id:null});
  expect(await db.prepare("SELECT 1 FROM department_heads WHERE company_id=? AND department_id=?").bind(f.company,moved).first()).toBeNull();
  expect(await db.prepare("SELECT person_id FROM authority_appointments WHERE company_id=? AND kind='head' AND scope_id=?").bind(f.company,moved).first())
    .toEqual({person_id:null});
});
it("binds organization-change proof in the independent review transaction and leaves stale proof unbound",async()=>{
  const reviewer=await f.member("organization-proof-reviewer","hr_admin");
  const proposal=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"create",kind:"branch",slug:`proof-${key().slice(0,8)}`,displayName:"Evidence branch",expectedVersion:0,reason:"Create a branch with reviewed proof"}),key(),true);
  const proof=await seedAttachmentSet(db,reviewer,{targetType:"organization_change",targetId:proposal.id,componentKind:"action",componentRef:"organization-change-review",purposeKey:"org_change_proof",expectedTargetVersion:proposal.version});
  const result=await decideOrganizationNodeChange(db,reviewer,proposal.id,{expectedVersion:proposal.version,decision:"approve",reason:"Registration and permit proof reviewed",attachmentSetIds:[proof.setId]},key());
  expect(result.state).toBe("applied");
  expect(await attachmentBindingState(db,proof.setId)).toMatchObject({set_state:"bound",link_state:"bound",binding_type:"organization_change_review"});

  const staleProposal=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"create",kind:"branch",slug:`stale-proof-${key().slice(0,8)}`,displayName:"Stale evidence branch",expectedVersion:0,reason:"Verify stale proof remains editable"}),key(),true);
  const staleProof=await seedAttachmentSet(db,reviewer,{targetType:"organization_change",targetId:staleProposal.id,componentKind:"action",componentRef:"organization-change-review",purposeKey:"org_change_proof",expectedTargetVersion:staleProposal.version});
  await expect(decideOrganizationNodeChange(db,reviewer,staleProposal.id,{expectedVersion:staleProposal.version+1,decision:"approve",reason:"Attempt review against a stale revision",attachmentSetIds:[staleProof.setId]},key())).rejects.toMatchObject({code:"STALE_VERSION"});
  expect(await attachmentBindingState(db,staleProof.setId)).toMatchObject({set_state:"draft",link_state:"draft"});
});
it("supports draft, correction rejection and requester cancellation with optimistic versions",async()=>{
  const reviewer=await f.member("organization-reviewer-2","hr_admin"),input=organizationNodeChangeSchema.parse({action:"create",kind:"branch",slug:`draft-${key().slice(0,8)}`,displayName:"Draft branch",branchId:null,targetNodeId:null,expectedNodeVersion:null,expectedVersion:0,reason:"Evaluate a possible branch"});
  const draftChange=await saveOrganizationNodeChange(db,f.owner,null,input,key(),false);
  await expect(saveOrganizationNodeChange(db,f.owner,draftChange.id,{...input,displayName:"Stale overwrite",expectedVersion:0},key(),true)).rejects.toMatchObject({status:409});
  expect((await organizationOverview(db,f.owner)).nodeChanges.find(c=>c.id===draftChange.id)).toMatchObject({display_name:"Draft branch",version:1,state:"draft"});
  await expect(decideOrganizationNodeChange(db,reviewer,draftChange.id,{expectedVersion:1,decision:"approve",reason:"Too early"},key())).rejects.toMatchObject({code:"CHANGE_NOT_SUBMITTED"});
  const submitted=await saveOrganizationNodeChange(db,f.owner,draftChange.id,{...input,expectedVersion:1},key(),true);
  await decideOrganizationNodeChange(db,reviewer,submitted.id,{expectedVersion:2,decision:"reject",reason:"Add regional operating evidence"},key());
  await expect(cancelNodeChangeOracle(db,f.owner,submitted.id,2,key())).rejects.toMatchObject({code:"CONFLICT"});
  await cancelNodeChangeOracle(db,f.owner,submitted.id,3,key());
  expect((await db.prepare("SELECT state,version FROM organization_node_changes WHERE id=?").bind(submitted.id).first())).toEqual({state:"cancelled",version:4});
  const history=(await organizationOverview(db,f.owner,{changeState:"cancelled"})).nodeChanges.find(c=>c.id===submitted.id);
  expect(history?.events?.map(event=>event.action)).toEqual(["drafted","submitted","rejected","cancelled"]);
  expect(history?.events?.[2].reason).toBe("Add regional operating evidence");
});

it("paginates and searches organization requests without exposing company review evidence to scoped staff",async()=>{
  for(let i=0;i<21;i++)await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({
    action:"create",kind:"branch",slug:`review-${i}-${key().slice(0,8)}`,displayName:`Review branch ${String(i).padStart(2,"0")}`,
    expectedVersion:0,reason:i===0?"Capacity 50% complete_approved":"Capacity review awaiting evidence",
  }),key(),false);
  const first=await organizationOverview(db,hr,{changeState:"draft",changeQuery:"Review branch"});
  const second=await organizationOverview(db,hr,{changeState:"draft",changeQuery:"Review branch",changePage:"2"});
  expect(first.changeQueue).toMatchObject({total:21,page:1,pages:2,pageSize:20});
  expect(first.nodeChanges).toHaveLength(20);expect(second.nodeChanges).toHaveLength(1);
  expect(new Set([...first.nodeChanges,...second.nodeChanges].map(c=>c.id)).size).toBe(21);
  const literal=await organizationOverview(db,hr,{changeState:"all",changeQuery:"50% complete_"});
  expect(literal.changeQueue.total).toBe(1);
  expect(literal.nodeChanges[0].events?.[0].reason).toBe("Capacity 50% complete_approved");
  const clamped=await organizationOverview(db,hr,{changeState:"draft",changePage:"99"});
  expect(clamped.changeQueue.page).toBe(2);
  const branchWorkspace:WorkContext={...hr,scope:{...hr.scope,kind:"branch",branchId:f.branch,branchSlug:"scoped-branch",branchName:"Scoped branch"}};
  for(const actor of [f.claimant,{...hr,assignmentScope:"branch" as const,branchId:f.branch},branchWorkspace]){
    const restricted=await organizationOverview(db,actor,{changeState:"all"});
    expect(restricted.canManageUnits).toBe(false);expect(restricted.nodeChanges).toEqual([]);expect(restricted.changeQueue.total).toBe(0);
    if (actor === f.claimant) expect(restricted.people.every(person => person.email === null && person.start_date === "" && person.end_date === null)).toBe(true);
  }
  await expect(saveOrganizationNodeChange(db,branchWorkspace,null,organizationNodeChangeSchema.parse({action:"create",kind:"branch",slug:"wrong-context",displayName:"Wrong context",reason:"Company review from branch workspace",expectedVersion:0}),key(),true)).rejects.toMatchObject({code:"COMPANY_AUTHORITY_REQUIRED"});
  const otherCompany=await organizationOverview(db,{...hr,companyId:`${f.company}-other`},{changeState:"all"});
  expect(otherCompany.nodeChanges).toEqual([]);
});


it("connects draft, review, correction, completion and cancellation to Work and durable Inbox links",async()=>{
  const input=organizationNodeChangeSchema.parse({action:"create",kind:"branch",slug:`queue-${key()}`,displayName:"Work queue branch",expectedVersion:0,reason:"Open a reviewed operating branch"});
  const proposal=await saveOrganizationNodeChange(db,f.owner,null,input,key(),false);
  const work=async(actor:WorkContext)=>(await organizationChangeWork(db,actor)).find(item=>item.id===proposal.id);
  const notices=async(actor:WorkContext)=>(await listStaffNotifications(db,actor)).filter(item=>item.record_id===proposal.id);
  expect(await work(f.owner)).toMatchObject({queue:"todo",canAct:true,relationships:["requested"]});
  expect(await work(hr)).toBeUndefined();expect(await notices(hr)).toEqual([]);
  const submitKey=key();
  await saveOrganizationNodeChange(db,f.owner,proposal.id,{...input,expectedVersion:1},submitKey,true);
  await saveOrganizationNodeChange(db,f.owner,proposal.id,{...input,expectedVersion:1},submitKey,true);
  expect(await work(f.owner)).toMatchObject({queue:"waiting",canAct:false});
  expect(await work(hr)).toMatchObject({queue:"todo",canAct:true,relationships:["approval"]});
  expect(await notices(hr)).toHaveLength(1);expect(await notices(f.owner)).toHaveLength(0);
  const href=(await notices(hr))[0].href;
  expect(href).toBe((await work(hr))!.href);
  const filters=Object.fromEntries(new URL(href,"https://example.test").searchParams);
  // The same link survives every state transition, independent of list pagination.
  expect((await organizationOverview(db,hr,filters)).nodeChanges.map(c=>c.id)).toEqual([proposal.id]);
  await decideOrganizationNodeChange(db,hr,proposal.id,{expectedVersion:2,decision:"reject",reason:"Include staffing and operating hours"},key());
  expect(await work(f.owner)).toMatchObject({queue:"todo",canAct:true,detail:"Include staffing and operating hours"});
  expect((await notices(f.owner))[0].message).toContain("returned for correction");
  await saveOrganizationNodeChange(db,f.owner,proposal.id,{...input,expectedVersion:3},key(),true);
  const decisionKey=key(),decision={expectedVersion:4,decision:"approve" as const,reason:"Revised staffing and operating hours verified"};
  await decideOrganizationNodeChange(db,hr,proposal.id,decision,decisionKey);
  await decideOrganizationNodeChange(db,hr,proposal.id,decision,decisionKey);
  expect(await work(f.owner)).toMatchObject({queue:"completed",canAct:false,status:"applied"});
  expect(await work(hr)).toMatchObject({queue:"completed",canAct:false});
  expect(await notices(f.owner)).toHaveLength(2);
  expect((await organizationOverview(db,hr,filters)).nodeChanges[0]).toMatchObject({id:proposal.id,state:"applied"});
  expect((await organizationOverview(db,hr,{changeId:"missing",changeState:"all"})).nodeChanges).toEqual([]);

  const cancelled=await saveOrganizationNodeChange(db,f.owner,null,{...input,slug:`cancel-${key()}`},key(),true);
  const cancelKey=key();await cancelNodeChangeOracle(db,f.owner,cancelled.id,1,cancelKey);
  await cancelNodeChangeOracle(db,f.owner,cancelled.id,1,cancelKey);
  expect((await listStaffNotifications(db,hr)).filter(n=>n.record_id===cancelled.id).map(n=>n.record_version).sort()).toEqual([1,2]);
  expect((await organizationChangeWork(db,hr)).find(n=>n.id===cancelled.id)).toBeUndefined();
  expect((await organizationChangeWork(db,f.owner)).find(n=>n.id===cancelled.id)).toMatchObject({queue:"completed",canAct:false});
});

it("removes Work, linked records and Inbox evidence when company authority expires or is revoked",async()=>{
  const reviewer=await f.member("notification-reviewer","hr_admin");
  const input=organizationNodeChangeSchema.parse({action:"create",kind:"branch",slug:`authority-${key()}`,displayName:"Restricted organization evidence",expectedVersion:0,reason:"Independent company review required"});
  const proposal=await saveOrganizationNodeChange(db,f.owner,null,input,key(),true);
  expect(await organizationChangeNotificationTarget(db,reviewer,proposal.id)).toBeTruthy();
  for(const actor of [f.claimant,{...reviewer,assignmentScope:"department" as const},{...reviewer,scope:{...reviewer.scope,kind:"branch" as const,branchId:f.branch,branchSlug:"branch",branchName:"Branch"}},{...reviewer,companyId:`${f.company}-other`}]){
    expect(await organizationChangeWork(db,actor)).toEqual([]);
    expect(await organizationChangeNotificationTarget(db,actor,proposal.id)).toBeNull();
  }
  await db.prepare("UPDATE assignments SET valid_until=1 WHERE id=?").bind(reviewer.assignmentId).run();
  expect(await organizationChangeWork(db,reviewer)).toEqual([]);
  expect(await listStaffNotifications(db,reviewer)).toEqual([]);
  expect((await organizationOverview(db,reviewer,{changeId:proposal.id})).nodeChanges).toEqual([]);
  await db.prepare("UPDATE assignments SET valid_until=9999999999999,revoked_at=? WHERE id=?").bind(Date.now(),reviewer.assignmentId).run();
  expect(await organizationChangeNotificationTarget(db,reviewer,proposal.id)).toBeNull();
  expect(await organizationChangeWork(db,reviewer)).toEqual([]);
  const second=await saveOrganizationNodeChange(db,f.owner,null,{...input,slug:`second-${key()}`},key(),true);
  expect(await db.prepare("SELECT 1 FROM staff_notifications WHERE user_id=? AND record_id=?").bind(reviewer.userId,second.id).first()).toBeNull();
});

it("keeps linked requester identities out of the independent review queue",async()=>{
  const proposal=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"create",kind:"branch",slug:`linked-${key()}`,displayName:"Linked identity branch",expectedVersion:0,reason:"Another person must review this proposal"}),key(),true);
  const linked={...hr,iam:{roleRevision:1,identityVersion:1,permissions:["organization.manage"],grantablePermissions:[],principalId:"linked-person",personId:null,personUserIds:[f.owner.userId,hr.userId],freshUntil:null}};
  expect((await organizationChangeWork(db,linked)).find(item=>item.id===proposal.id)).toMatchObject({queue:"waiting",canAct:false,relationships:["team"]});
  const before=(await db.prepare("SELECT count(*) n FROM staff_notifications WHERE record_id=?").bind(proposal.id).first())!;
  await expect(decideOrganizationNodeChange(db,linked,proposal.id,{expectedVersion:1,decision:"approve",reason:"Cannot review through another account"},key())).rejects.toMatchObject({code:"INDEPENDENT_REVIEW_REQUIRED"});
  expect(await db.prepare("SELECT count(*) n FROM staff_notifications WHERE record_id=?").bind(proposal.id).first()).toEqual(before);
  for(const user of [f.owner,hr])await db.prepare("INSERT INTO iam_members(company_id,user_id,principal_id,person_id) VALUES(?,?,?,?)")
    .bind(f.company,user.userId,`principal-${user.userId}`,`person-${f.owner.userId}`).run();
  // A stale context without personUserIds must still use current identity linkage.
  expect((await organizationChangeWork(db,hr)).find(item=>item.id===proposal.id)?.canAct).toBe(false);
  expect((await organizationOverview(db,hr,{changeId:proposal.id})).nodeChanges[0].canReview).toBe(false);
  await expect(decideOrganizationNodeChange(db,hr,proposal.id,{expectedVersion:1,decision:"approve",reason:"Linked since the page was loaded"},key())).rejects.toMatchObject({code:"INDEPENDENT_REVIEW_REQUIRED"});
  const next=await saveOrganizationNodeChange(db,f.owner,null,organizationNodeChangeSchema.parse({action:"create",kind:"branch",slug:`linked-next-${key()}`,displayName:"Next linked identity proposal",expectedVersion:0,reason:"Independent reviewer only"}),key(),true);
  expect(await db.prepare("SELECT 1 FROM staff_notifications WHERE record_id=? AND user_id=?").bind(next.id,hr.userId).first()).toBeNull();
});

it("runs Company setup acceptance with readiness blockers, independent review, history and revocation",async()=>{
  const readiness=await companyBusinessAcceptance(db,f.owner);
  expect(readiness.status).toBe("draft");
  expect(readiness.canSubmit).toBe(false);
  expect(readiness.checks.find(check=>check.id==="staff-ready")?.ready).toBe(false);
  await expect(submitCompanyBusinessAcceptance(db,f.owner,{reason:"Initial Company operating setup reviewed"},key())).rejects.toMatchObject({code:"COMPANY_SETUP_INCOMPLETE"});

  await db.prepare("UPDATE hr_engagements SET position_id=?,level_id=?,manager_person_id=? WHERE company_id=? AND person_id<>?").bind(staffPosition,level(6),`person-${f.owner.userId}`,f.company,`person-${f.owner.userId}`).run();
  const ready=await companyBusinessAcceptance(db,f.owner);
  expect(ready.canSubmit).toBe(true);
  const submitted=await submitCompanyBusinessAcceptance(db,f.owner,{reason:"All Company structure evidence reviewed"},key());
  expect(submitted).toMatchObject({status:"submitted",version:1});
  expect(await companyBusinessAcceptanceWork(db,hr)).toMatchObject([{id:f.company,queue:"todo",canAct:true,relationships:["approval"]}]);
  expect((await listStaffNotifications(db,hr)).find(notification=>notification.record_type==="company_business_acceptance"&&notification.record_id===f.company)?.href).toBe("/settings/business-readiness#company-setup-acceptance");
  expect((await companyBusinessAcceptance(db,hr)).canReview).toBe(true);
  await expect(decideCompanyBusinessAcceptance(db,f.owner,{expectedVersion:1,decision:"accept",reason:"Independent review is required"},key())).rejects.toMatchObject({code:"INDEPENDENT_REVIEW_REQUIRED"});
  const rejected=await decideCompanyBusinessAcceptance(db,hr,{expectedVersion:1,decision:"reject",reason:"Attach the final staff placement evidence"},key());
  expect(rejected).toMatchObject({status:"rejected",version:2});
  const resubmitted=await submitCompanyBusinessAcceptance(db,f.owner,{reason:"Final staff placement evidence attached"},key());
  expect(resubmitted).toMatchObject({status:"submitted",version:3});
  const accepted=await decideCompanyBusinessAcceptance(db,hr,{expectedVersion:3,decision:"accept",reason:"Structure and staff placement independently verified"},key());
  expect(accepted).toMatchObject({status:"accepted",version:4});
  expect((await companyBusinessAcceptance(db,f.owner)).status).toBe("accepted");
  const revoked=await revokeCompanyBusinessAcceptance(db,f.owner,{expectedVersion:4,reason:"Company structure changed; reopen setup review"},key());
  expect(revoked).toMatchObject({status:"revoked",version:5});
  expect((await db.prepare("SELECT action,version FROM company_business_acceptance_events WHERE company_id=? ORDER BY version").bind(f.company).all()).results).toEqual([{action:"submitted",version:1},{action:"rejected",version:2},{action:"submitted",version:3},{action:"accepted",version:4},{action:"revoked",version:5}]);
});

it("restores Company acceptance and notices on final review outbox failure, then permits lost-response replay with current authority",async()=>{
 await db.prepare("UPDATE hr_engagements SET position_id=?,level_id=?,manager_person_id=? WHERE company_id=? AND person_id<>?").bind(staffPosition,level(6),`person-${f.owner.userId}`,f.company,`person-${f.owner.userId}`).run();
 const submitKey=key(),submitInput={reason:"All Company structure and placement evidence reviewed"},submitted=await submitCompanyBusinessAcceptance(db,f.owner,submitInput,submitKey);expect(await submitCompanyBusinessAcceptance(db,f.owner,submitInput,submitKey)).toEqual(submitted);
 const command=key(),input={expectedVersion:1,decision:"accept" as const,reason:"Independent Company readiness approval"},fault=`company_acceptance_outbox_fault_${crypto.randomUUID().replaceAll("-","")}`;
 const state=async()=>Promise.all([
  db.prepare("SELECT * FROM company_business_acceptance WHERE company_id=?").bind(f.company).first(),
  db.prepare("SELECT * FROM company_business_acceptance_events WHERE company_id=? ORDER BY version,id").bind(f.company).all().then(rows=>rows.results),
  db.prepare("SELECT * FROM staff_notifications WHERE company_id=? AND record_type='company_business_acceptance' ORDER BY id").bind(f.company).all().then(rows=>rows.results),
 ]),before=await state();
 await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'COMPANY_ACCEPTANCE_FINAL_OUTBOX' USING ERRCODE='23514';END;$$;CREATE TRIGGER ${fault} AFTER INSERT ON outbox_events FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}();`);
 try{
  await expect(decideCompanyBusinessAcceptance(db,hr,input,command)).rejects.toThrow("COMPANY_ACCEPTANCE_FINAL_OUTBOX");expect(await state()).toEqual(before);
  for(const table of ["command_receipts","audit_events","outbox_events","command_assertions"])expect(await db.prepare(`SELECT count(*) n FROM ${table} WHERE command_id=?`).bind(command).first("n")).toBe(0);
 }finally{await db.exec(`DROP TRIGGER ${fault} ON outbox_events;DROP FUNCTION ${fault}();`);}
 const accepted=await decideCompanyBusinessAcceptance(db,hr,input,command);expect(accepted).toMatchObject({status:"accepted",version:2});expect(await decideCompanyBusinessAcceptance(db,hr,input,command)).toEqual(accepted);
 await expect(decideCompanyBusinessAcceptance(db,hr,{...input,reason:"A changed command cannot reuse its receipt"},command)).rejects.toMatchObject({code:"IDEMPOTENCY_CONFLICT"});
 for(const table of ["command_receipts","audit_events","outbox_events"])expect(await db.prepare(`SELECT count(*) n FROM ${table} WHERE command_id=?`).bind(command).first("n")).toBe(1);
 await db.prepare("UPDATE assignments SET revoked_at=? WHERE id=?").bind(Date.now(),hr.assignmentId).run();await expect(decideCompanyBusinessAcceptance(db,hr,input,command)).rejects.toMatchObject({code:"COMPANY_AUTHORITY_REQUIRED"});
 const revokeKey=key(),revokeInput={expectedVersion:2,reason:"Company placement changed after retained review"},revoked=await revokeCompanyBusinessAcceptance(db,f.owner,revokeInput,revokeKey);expect(await revokeCompanyBusinessAcceptance(db,f.owner,revokeInput,revokeKey)).toEqual(revoked);expect(revoked).toMatchObject({status:"revoked",version:3});
});

it("commits only one concurrent independent Company acceptance review and rejects stale new commands",async()=>{
 await db.prepare("UPDATE hr_engagements SET position_id=?,level_id=?,manager_person_id=? WHERE company_id=? AND person_id<>?").bind(staffPosition,level(6),`person-${f.owner.userId}`,f.company,`person-${f.owner.userId}`).run();await submitCompanyBusinessAcceptance(db,f.owner,{reason:"Current placement evidence for concurrent review"},key());
 await expect(decideCompanyBusinessAcceptance(db,hr,{expectedVersion:2,decision:"accept",reason:"A stale version cannot be approved"},key())).rejects.toMatchObject({code:"STALE_VERSION"});
 const keys=[key(),key()],input={expectedVersion:1,decision:"accept" as const,reason:"Independent current version approval"},results=await Promise.allSettled(keys.map(command=>decideCompanyBusinessAcceptance(db,hr,input,command)));
 expect(results.filter(value=>value.status==="fulfilled")).toHaveLength(1);expect(results.filter(value=>value.status==="rejected")).toHaveLength(1);
 expect(await db.prepare("SELECT status,version FROM company_business_acceptance WHERE company_id=?").bind(f.company).first()).toEqual({status:"accepted",version:2});expect((await db.prepare("SELECT action FROM company_business_acceptance_events WHERE company_id=? ORDER BY version").bind(f.company).all()).results).toEqual([{action:"submitted"},{action:"accepted"}]);
 expect(await db.prepare("SELECT count(*) n FROM command_receipts WHERE command_id IN (?,?)").bind(...keys).first("n")).toBe(1);
});
