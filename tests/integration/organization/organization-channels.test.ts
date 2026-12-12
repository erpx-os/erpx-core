import { beforeAll,beforeEach,expect,it,vi } from "vitest";
import { env,applyMigrations } from "../../support/runtime-env";
import { expenseFixture,expenseDb as db,key } from "../../support/helpers/expense-fixture";
import {sendMessagingMessage,messageSchema,messagingGuard,manageMessaging} from '@erpx/collaboration-server/public/messaging';
import { stageOrganizationChannels } from '@erpx/collaboration-server/public/organization-channels';
import {messagingRoom} from '@erpx/collaboration-server/public/messaging-read';
import {commitWorkflowCommand} from "../../support/helpers/native-workflow-commit";
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:db,files:env.H001_FILES}),runtimeEnv:async()=>env}));
let f:Awaited<ReturnType<typeof expenseFixture>>;
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);await applyMigrations(env.CONTROL_DB,env.CONTROL_TEST_MIGRATIONS);});
beforeEach(async()=>{f=await expenseFixture();});
it("derives company, branch and department channels from placement without owner privilege",async()=>{
  await db.batch(await stageOrganizationChannels(db,f.company,Date.now(),Date.now()));
  for (const id of [f.company,f.branch,f.department])
    expect((await messagingRoom(db,f.claimant,`org-channel-${id}`)).organization_node_id).toBe(id);
  await expect(messagingRoom(db,f.claimant,`org-channel-${f.accountsDepartment}`)).rejects.toMatchObject({status:404});
  await expect(messagingRoom(db,f.owner,`org-channel-${f.department}`)).rejects.toMatchObject({status:404});
  await expect(manageMessaging(db,f.claimant,`org-channel-${f.department}`,false,{name:"Hijack",members:[],expectedVersion:1},key())).rejects.toMatchObject({status:403});
});
it("transfers revoke old history and file access immediately and expose new channel history",async()=>{
  await db.batch(await stageOrganizationChannels(db,f.company,Date.now(),Date.now()));const old=`org-channel-${f.department}`,next=`org-channel-${f.accountsDepartment}`;
  await sendMessagingMessage(db,f.owner,next,messageSchema.parse({body:"Earlier team history"}),key());
  await db.prepare("UPDATE hr_engagements SET department_id=? WHERE person_id=?").bind(f.accountsDepartment,`person-${f.claimant.userId}`).run();
  await db.prepare("INSERT INTO messaging_room_members(room_id,user_id) VALUES(?,?)").bind(old,f.claimant.userId).run();
  await expect(messagingRoom(db,f.claimant,old)).rejects.toMatchObject({status:404});
  expect((await messagingRoom(db,f.claimant,next)).last_seq).toBe(1);
  expect(await db.prepare("SELECT body FROM messaging_messages WHERE room_id=? AND seq=1").bind(next).first("body")).toBe("Earlier team history");
});
it("rejects a send after departure even with cached membership and retains messages",async()=>{
  await db.batch(await stageOrganizationChannels(db,f.company,Date.now(),Date.now()));const room=`org-channel-${f.department}`,command=key();
  await sendMessagingMessage(db,f.claimant,room,messageSchema.parse({body:"Recorded before departure"}),key());
  const guard=messagingGuard(db,f.claimant,command,room);
  await db.prepare("UPDATE hr_engagements SET status='ended' WHERE person_id=?").bind(`person-${f.claimant.userId}`).run();
  await expect(commitWorkflowCommand(db,f.claimant,command,"messaging.test",{},room,1,{id:room},[guard])).rejects.toMatchObject({status:409});
  await expect(messagingRoom(db,f.claimant,room)).rejects.toMatchObject({status:404});
  expect((await messagingRoom(db,f.head,room)).last_seq).toBe(1);
  expect(await db.prepare("SELECT body FROM messaging_messages WHERE room_id=? AND seq=1").bind(room).first("body")).toBe("Recorded before departure");
});
