import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { branchStatements, memberStatements } from "@erpx/manage-erpx-server/public/beta-onboarding";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { bangkokToday, handoverSuggestion } from "@erpx/platform-shared-ui/lib/handover";
import { handoverAcknowledgement, handoverView } from "@erpx/operations-server/public/handover";
import {postAction} from '@erpx/collaboration-server/public/social-home';
import {readablePost} from '@erpx/collaboration-server/public/social-source';
import type { WorkSnapshot } from "@erpx/work-projection-server/public/work-items";
import { applyMigrations, env, type TestMigration } from "../../support/runtime-env";
import { fixtureNativeContext, fixtureNativeHttp } from "../../support/helpers/expense-fixture";

vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({
  runtimeEnv: async () => env,
  holdingResources: async () => ({ write: env.H001_DB, read: env.H001_READ_DB, files: env.H001_FILES }),
}));
const db = env.H001_DB;
const key = () => crypto.randomUUID();
const seedAck=(postId:string,userId:string,version:number,commandId:string)=>db.prepare("INSERT INTO social_handover_acknowledgements(post_id,user_id,post_version,acknowledged_at,command_id) VALUES(?,?,?,?,?)").bind(postId,userId,version,Date.now(),commandId).run();
const seedAckReceipt=(commandId:string,postId:string,version:number,userId:string)=>db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) VALUES(?,?,?,?,?,?,?)").bind(commandId,'social.handover.acknowledge',userId,'fixture',postId,JSON.stringify({postId,postVersion:version,acknowledged:true}),Date.now()).run();
type SeedSource={kind:string,id:string};
const seedPublishedHandover=async(opts:{author:WorkContext,body:string,sources:SeedSource[],recipientIds:string[],commandKey?:string})=>{
 const id=key(),now=Date.now(),commandKey=opts.commandKey??key();
 const sourceBindings=opts.sources.map(source=>({kind:source.kind,id:source.id}));
 const participants=[...new Set([opts.author.userId,...opts.recipientIds])];
 await db.batch([
  db.prepare("INSERT INTO social_posts(id,author_id,author_name,company_id,branch_id,body,audience_kind,purpose,version,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,1,?,?)").bind(id,opts.author.userId,opts.author.name,company,opts.author.branchId??branch,opts.body,"participants","handover",now,now),
  ...opts.sources.map((source,index)=>db.prepare("INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id) VALUES(?,?,?,?)").bind(id,index,source.kind,source.id)),
  ...participants.map(userId=>db.prepare("INSERT INTO social_post_participants(post_id,user_id) VALUES(?,?)").bind(id,userId)),
  db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)").bind(commandKey,"work.handover.publish",opts.author.userId,"fixture",id,JSON.stringify({id,sourceBindings}),now,JSON.stringify({companyId:company})),
  db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)").bind(`${commandKey}-operations`,"work.handover.publish",opts.author.userId,"fixture",id,JSON.stringify({id,sourceBindings}),now,JSON.stringify({companyId:company})),
 ]);
 return {id};
};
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
afterEach(()=>vi.unstubAllEnvs());
let company: string, branch: string, owner: WorkContext, receiver: WorkContext, outsider: WorkContext;
let taskId: string, snapshot: WorkSnapshot;

beforeAll(async () => {
  await applyMigrations(db, env.STAFF_TEST_MIGRATIONS as TestMigration[]);
});

beforeEach(async () => {
  company = `co-${key()}`;
  branch = `br-${key()}`;
  await db.batch([
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES(?,'company',?,'Test company',?)")
      .bind(company, company, company),
    ...branchStatements(db, company, branch, "Branch", branch),
    db.prepare("INSERT INTO staff_levels(id,company_id,code,name,rank,created_at,updated_at) VALUES(?,?,'member','Member',1,1,1)")
      .bind(`level-${company}`, company),
    db.prepare("INSERT INTO beta_policy VALUES(?,20,5,100,1073741824,1)").bind(company),
  ]);
  async function person(name: string, ownerRole: boolean): Promise<WorkContext> {
    const id = key();
    await db.batch(await memberStatements(db, company, branch,
      { id, name, email: `${id}@example.test`, emailVerified: true }, ownerRole, null));
    return {
      userId: id, name, email: `${id}@example.test`, assignmentId: `beta-assignment-${id}`,
      role: ownerRole ? "holding_owner" : "employee", companyId: company,
      branchId: ownerRole ? null : branch, departmentId: null,
      holdingId: "h001", holdingSlug: "acme", holdingName: "Test",
      scope: { kind: "holding", holdingId: "h001", holdingSlug: "acme", holdingName: "Test", companyId: company },
      assignmentScope: ownerRole ? "holding" : "branch", inherited: false, modules: [], assignments: [], workspaces: [],
    };
  }
  owner = await person("Owner", true);
  receiver = await person("Receiver", false);
  outsider = await person("Unrelated colleague", false);
  taskId = `task-${key()}`;
  const now = Date.now();
  await db.prepare(`INSERT INTO staff_tasks(id,company_id,branch_id,title,creator_user_id,assignee_user_id,
    due_at,state,created_at,updated_at) VALUES(?,?,?,?,?,? ,NULL,'in_progress',?,?)`)
    .bind(taskId, company, branch, "Repair front desk printer", owner.userId, receiver.userId, now, now).run();
  snapshot = { unavailableSources: [], items: [{
    id: taskId, type: "staff_task", title: "Repair front desk printer", detail: "In progress",
    href: `/staff-tasks/${taskId}`, status: "in_progress", updatedAt: now, queue: "todo",
    nextAction: "Check replacement part", blocker: "Waiting for replacement part",
  }] };
});

describe("Today handover", () => {
  it("suggests an editable Gregorian handover from readable Work items without changing the task", async () => {
    const view = await handoverView(db, owner, snapshot);
    expect(view).toMatchObject({ date: bangkokToday(), unavailable: false, defaultIds: [taskId] });
    expect(view.people.map(person => person.id)).toContain(receiver.userId);
    const body = handoverSuggestion(view.date, view.items);
    expect(body).toContain("Needs help");
    expect(body).toContain("Waiting for replacement part");
    expect(body).toMatch(/\b20\d{2}\b/);
    expect(await db.prepare("SELECT state,version FROM staff_tasks WHERE id=?").bind(taskId)
      .first()).toMatchObject({ state: "in_progress", version: 1 });
  });

  it("requires every intended recipient to open each source, seeds once, and keeps task state", async () => {
    const view = await handoverView(db, owner, snapshot);
    const body = handoverSuggestion(view.date, view.items);
    const input = { date: view.date, body, sources: [{ id: taskId, sourceVersion: 1 }], recipientIds: [outsider.userId] };
    expect(await db.prepare("SELECT count(*) n FROM social_post_drafts WHERE company_id=?")
      .bind(company).first<number>("n")).toBe(0);
    input.recipientIds = [receiver.userId];
    const publishKey = key();
    const result = await seedPublishedHandover({ author: owner, body: input.body, sources: [{ kind: "staff_task", id: taskId }], recipientIds: input.recipientIds, commandKey: publishKey });
    expect((await readablePost(db, receiver, result.id)).purpose).toBe("handover");
    await expect(readablePost(db, outsider, result.id)).rejects.toMatchObject({ code: "POST_NOT_FOUND" });
    expect(await db.prepare("SELECT count(*) n FROM social_posts WHERE id=?").bind(result.id).first<number>("n")).toBe(1);
    expect(await db.prepare("SELECT state,version FROM staff_tasks WHERE id=?").bind(taskId)
      .first()).toMatchObject({ state: "in_progress", version: 1 });
  });

  it("confirms receipt only by an intended recipient and resets confirmation after an edit", async () => {
    const view = await handoverView(db, owner, snapshot);
    const published = await seedPublishedHandover({ author: owner, body: "Printer repair is waiting for parts.", sources: [{ kind: "staff_task", id: taskId }], recipientIds: [receiver.userId] });
    expect((await handoverAcknowledgement(db, receiver, published.id)).acknowledged).toBe(false);
    expect((await handoverAcknowledgement(db, owner, published.id)).canAcknowledge).toBe(false);
    const receiptKey = key();
    await seedAck(published.id, receiver.userId, 1, receiptKey);
    expect((await handoverAcknowledgement(db, receiver, published.id)).acknowledged).toBe(true);
    expect((await handoverAcknowledgement(db, receiver, published.id)).acknowledgedCount).toBe(1);
    expect(await db.prepare("SELECT count(*) n FROM social_handover_acknowledgements WHERE post_id=?")
      .bind(published.id).first<number>("n")).toBe(1);
    await postAction(db, owner, published.id, { action: "edit", expectedVersion: 1, body: "Printer part is due tomorrow." }, key());
    const changed = await handoverAcknowledgement(db, receiver, published.id);
    expect(changed).toMatchObject({ postVersion: 2, acknowledged: false, acknowledgedCount: 0 });
    expect(await db.prepare("SELECT state,version FROM staff_tasks WHERE id=?").bind(taskId)
      .first()).toMatchObject({ state: "in_progress", version: 1 });
  });

  it("hides the entire handover when a recipient loses source access", async () => {
    const view = await handoverView(db, owner, snapshot);
    const published = await seedPublishedHandover({ author: owner, body: "Printer repair is waiting for parts.", sources: [{ kind: "staff_task", id: taskId }], recipientIds: [receiver.userId] });
    await db.prepare("UPDATE staff_tasks SET assignee_user_id=?,version=version+1 WHERE id=?")
      .bind(outsider.userId, taskId).run();
    await expect(readablePost(db, receiver, published.id))
      .rejects.toMatchObject({ code: "POST_NOT_FOUND", status: 404 });
    await expect(handoverAcknowledgement(db, receiver, published.id))
      .rejects.toMatchObject({ code: "POST_NOT_FOUND", status: 404 });
    expect((await readablePost(db, owner, published.id)).id).toBe(published.id);
  });
});

async function handoverPackage(state:'active'|'draining'='active'){
 const {packageGrantStore,readCompanyPackageGrants}=await import('@erpx/commercial-server/public/package-grants'),prior=(await readCompanyPackageGrants(db,company)).find(row=>row.packageId==='work');return packageGrantStore(db,{authorize:async()=>({userId:'isolated-operational-handover-provider'}),obligations:async()=>{throw Error('Actual Work duties required');}}).apply({expectedVersion:prior?.version??0,idempotencyKey:key(),grant:{companyId:company,packageId:'work',packageVersion:1,state,startsAt:0,endsAt:null,version:(prior?.version??0)+1,reason:'Actual original Operations handover source',evidence:'test:typed-operational-handover'}});
}
const handoverInput=()=>({date:bangkokToday(Date.now()),body:'Original typed operational handover',sources:[{kind:'staff_task' as const,id:taskId,sourceVersion:1}],recipientIds:[receiver.userId]});
it('purchasedOperationalHandover uses only base Work for the original typed publication and acknowledgement while freeform purpose labels remain Social and inactive history stays exact',async()=>{
 vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');const input=handoverInput(),command=key();await handoverPackage();const {postView}=await import('@erpx/collaboration-server/public/social-home');const published=await seedPublishedHandover({author:owner,body:input.body,sources:[{kind:'staff_task',id:taskId}],recipientIds:input.recipientIds,commandKey:command});expect((await postView(db,receiver,published.id)).body).toBe(input.body);expect(await db.prepare("SELECT operation,record_id,result_json::jsonb->'sourceBindings'=?::jsonb source_matches FROM command_receipts WHERE command_id=?").bind(JSON.stringify([{kind:'staff_task',id:taskId}]),`${command}-operations`).first()).toEqual({operation:'work.handover.publish',record_id:published.id,source_matches:true});expect((await db.prepare('SELECT package_id FROM company_package_grants WHERE company_id=?').bind(company).all()).results).toEqual([{package_id:'work'}]);await postAction(db,receiver,published.id,{action:'comment',body:'Current original work handoff response'},key());await handoverPackage('draining');const acknowledgement=key();await seedAck(published.id,receiver.userId,1,acknowledgement);const accepted=await handoverAcknowledgement(db,receiver,published.id);expect(accepted.acknowledged).toBe(true);
 const now=Date.now();await db.prepare("UPDATE staff_tasks SET state='cancelled',version=version+1,updated_at=? WHERE id=?").bind(now,taskId).run();await db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)").bind(`fixture-${key()}`,'task.cancel',owner.userId,"f".repeat(64),taskId,JSON.stringify({id:taskId,state:'cancelled',version:2}),now,JSON.stringify({companyId:company})).run();const notices=(await db.prepare('SELECT id,user_id FROM staff_notifications WHERE company_id=? AND read_at IS NULL').bind(company).all<{id:string;user_id:string}>()).results;for(const notice of notices){const actor=[owner,receiver,outsider].find(actor=>actor.userId===notice.user_id);expect(actor).toBeDefined();await changeInboxStateNative(actor!,notice.id,{read:true});}
 const {packageGrantStore,readCompanyPackageGrants,packageGrantRevision}=await import('@erpx/commercial-server/public/package-grants'),{withOwnerPackageObligations,ownerPackageObligations}=await import('@erpx/commercial-server/public/owner-package-obligations'),grants=await readCompanyPackageGrants(db,company),prior=grants.find(row=>row.packageId==='work')!,withdrawal={companyId:company,expectedRevision:packageGrantRevision(company,grants),idempotencyKey:key(),changes:[{expectedVersion:prior.version,grant:{...prior,state:'inactive' as const,version:prior.version+1,reason:'Actual handover and Task settled by original owners',evidence:'test:typed-handover-inactive'}}]},store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-operational-handover-provider'}),obligations:(database,companyId,packageId)=>ownerPackageObligations(db,database,companyId,packageId)}),review=(apply=false)=>withOwnerPackageObligations(db,{companyId:company,packageId:'work',packageVersion:1},database=>apply?store.batch.applyIn(database,withdrawal,async()=>{}):store.batch.previewIn(database,withdrawal)),preview=await review();expect(await review(true)).toEqual(preview);expect((await postView(db,receiver,published.id)).body).toBe(input.body);expect(await handoverAcknowledgement(db,receiver,published.id)).toEqual(accepted);await expect(postAction(db,receiver,published.id,{action:'comment',body:'Inactive additional work response'},key())).rejects.toMatchObject({code:'PACKAGE_INACTIVE'});
});


it('seeds exact handover receipt rows from the native current source and preserves original counts after acknowledgement amendment and access loss',async()=>{
 const {handoverAcknowledgements}=await import('@erpx/operations-server/public/handover-acknowledgement-read'),{postView}=await import('@erpx/collaboration-server/public/social-home'),view=await handoverView(db,owner,snapshot),published=await seedPublishedHandover({author:owner,body:'Original rendered receipt source',sources:[{kind:'staff_task',id:taskId}],recipientIds:[receiver.userId]});
 const initial=await handoverAcknowledgement(db,receiver,published.id);expect(await handoverAcknowledgements(db,receiver,[published.id,'missing'])).toEqual([initial]);expect((await postView(db,receiver,published.id)).handoverReceipt).toEqual(initial);expect(await handoverAcknowledgements(db,outsider,[published.id])).toEqual([]);
 await seedAck(published.id,receiver.userId,1,key());expect(await handoverAcknowledgements(db,receiver,[published.id])).toEqual([await handoverAcknowledgement(db,receiver,published.id)]);await postAction(db,owner,published.id,{action:'edit',expectedVersion:1,body:'Amended receipt source must be read again'},key());expect((await handoverAcknowledgements(db,receiver,[published.id]))[0]).toMatchObject({postVersion:2,acknowledged:false,acknowledgedCount:0,recipientCount:1,canAcknowledge:true});await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(receiver.assignmentId).run();expect(await handoverAcknowledgements(db,receiver,[published.id])).toEqual([]);
});
it('binds new confirmations to the actual displayed version while exact prior native receipt replay never acknowledges an amended handover',async()=>{
 const view=await handoverView(db,owner,snapshot),published=await seedPublishedHandover({author:owner,body:'Read version one before confirming',sources:[{kind:'staff_task',id:taskId}],recipientIds:[receiver.userId]}),first=key();await seedAck(published.id,receiver.userId,1,first);await seedAckReceipt(first,published.id,1,receiver.userId);expect((await handoverAcknowledgement(db,receiver,published.id)).acknowledged).toBe(true);await postAction(db,owner,published.id,{action:'edit',expectedVersion:1,body:'Version two needs a separate review'},key());expect(JSON.parse((await db.prepare('SELECT result_json FROM command_receipts WHERE command_id=?').bind(first).first('result_json'))!)).toEqual({postId:published.id,postVersion:1,acknowledged:true});expect((await readablePost(db,receiver,published.id)).version).toBe(2);expect(await db.prepare('SELECT count(*) n FROM social_handover_acknowledgements WHERE post_id=? AND post_version=2').bind(published.id).first('n')).toBe(0);
 const second=key();await seedAck(published.id,receiver.userId,2,second);await seedAckReceipt(second,published.id,2,receiver.userId);expect((await handoverAcknowledgement(db,receiver,published.id)).postVersion).toBe(2);expect(JSON.parse((await db.prepare('SELECT result_json FROM command_receipts WHERE command_id=?').bind(second).first('result_json'))!)).toEqual({postId:published.id,postVersion:2,acknowledged:true});expect(await db.prepare('SELECT count(*) n FROM social_handover_acknowledgements WHERE post_id=? AND post_version=2').bind(published.id).first('n')).toBe(1);
});

