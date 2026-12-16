import { seedMessagingTeam } from "../../support/helpers/messaging-team-seed";
import type {FileStore} from '@erpx/platform-runtime-server/public/runtime/types';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { env, applyMigrations } from "../../support/runtime-env";
import {
  expenseFixture,
  expenseDb as db,
  key,
} from "../../support/helpers/expense-fixture";
import {createMessagingRoom,createMessagingChannel,messagingPeople,sendMessagingMessage,messageSchema} from '@erpx/collaboration-server/public/messaging';
import { messagingPurchaseControls } from '@erpx/collaboration-server/adapters/messaging-purchases';
import {messagingRoom} from '@erpx/collaboration-server/public/messaging-read';
import {createAttachmentSet,reserveAttachmentFile,completeAttachmentUpload,scanAttachmentNow} from '@erpx/files-server/public/attachments/service';
import {withdrawSeededAttachment} from "../../support/helpers/attachment-v2";
import { uploadMessagingFile } from "@erpx/collaboration-server/public/messaging-files";

vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({
  holdingResources: async () => ({ write: db, files: env.H001_FILES }),
  runtimeEnv: async () => env,
}));
vi.mock("@erpx/files-server/public/attachments/scanner", () => ({
  attachmentScannerReadiness: async () => ({
    enabled: true,
    ready: true,
    engine: "ClamAV messaging test",
    definitionUpdatedAt: Date.now(),
    error: null,
  }),
  scanAttachmentBytes: async () => ({
    clean: true,
    signature: null,
    engine: "ClamAV messaging test",
    definitionUpdatedAt: Date.now(),
  }),
}));
vi.mock("@erpx/files-server/public/attachments/preview", async () => {
  const actual = await vi.importActual<
    typeof import("@erpx/files-server/public/attachments/preview")
  >("@erpx/files-server/public/attachments/preview");
  return {
    ...actual,
    attachmentPreviewReadiness: async () => ({
      ready: true,
      heifConvert: "/test/heif-convert",
      pdftoppm: "/test/pdftoppm",
      error: null,
    }),
    sanitizedAttachmentPreview: async () => null,
  };
});
import {packageGrantStore,readCompanyPackageGrants,packageGrantRevision} from '@erpx/commercial-server/public/package-grants';
import {withOwnerPackageObligations,ownerPackageObligations} from '@erpx/commercial-server/public/owner-package-obligations';
afterEach(()=>vi.unstubAllEnvs());
let f: Awaited<ReturnType<typeof expenseFixture>>;
beforeAll(async () => {
  await applyMigrations(db, env.STAFF_TEST_MIGRATIONS);
  await applyMigrations(env.CONTROL_DB, env.CONTROL_TEST_MIGRATIONS);
});
beforeEach(async () => {
  f = await expenseFixture();
  for (const actor of [f.claimant, f.head, f.owner, f.reviewer])
    await env.CONTROL_DB.prepare(
      'INSERT INTO "user"(id,name,email,emailVerified,createdAt,updatedAt) VALUES(?,?,?,1,1,1)',
    )
      .bind(actor.userId, actor.name, `${actor.userId}@example.invalid`)
      .run();
});
const send = (
  room: string,
  body: string,
  actor = f.claimant,
  id = key(),
  files: string[] = [],
) =>
  sendMessagingMessage(
    db,
    actor,
    room,
    messageSchema.parse({ body, files }),
    id,
  );
const direct = () =>
  createMessagingRoom(
    db,
    f.claimant,
    { kind: "direct", name: "", members: [f.head.userId] },
    key(),
  );

async function persistedMessageBodies(roomId: string): Promise<string[]> {
  const rows = await db.prepare("SELECT body FROM messaging_messages WHERE room_id=? ORDER BY seq")
    .bind(roomId).all<{ body: string }>();
  return rows.results.map(row => row.body);
}

it("uses real company accounts, reuses direct pairs, persists messages and tracks reading", async () => {
  expect((await messagingPeople(db, f.claimant)).map((p) => p.id)).toContain(
    f.head.userId,
  );
  const [a, b] = await Promise.all([
    direct(),
    createMessagingRoom(
      db,
      f.head,
      { kind: "direct", name: "", members: [f.claimant.userId] },
      key(),
    ),
  ]);
  expect(a.id).toBe(b.id);
  const id = key();
  await send(a.id, "Hello", f.claimant, id);
  await send(a.id, "Hello", f.claimant, id);
  await expect(send(a.id, "Changed", f.claimant, id)).rejects.toMatchObject({
    status: 409,
  });
  expect(await persistedMessageBodies(a.id)).toEqual(["Hello"]);
  await send(a.id, "Hi back", f.head);
  expect(await persistedMessageBodies(a.id)).toEqual(["Hello", "Hi back"]);
  await expect(messagingRoom(db, f.owner, a.id)).rejects.toMatchObject({
    status: 404,
  });
  await expect(
    messagingRoom(db, { ...f.head, companyId: "another-company" }, a.id),
  ).rejects.toMatchObject({ status: 404 });
});
it("paginates without gaps and orders concurrent sends", async () => {
  const { id } = await direct();
  for (let i = 0; i < 54; i++) await send(id, `Message ${i}`);
  await Promise.all([send(id, "Concurrent A"), send(id, "Concurrent B")]);
  const rows = (await db.prepare("SELECT seq FROM messaging_messages WHERE room_id=? ORDER BY seq")
    .bind(id).all<{ seq: number }>()).results;
  expect(rows.map(row => row.seq)).toEqual(Array.from({ length: 56 }, (_, i) => i + 1));
});
it("group membership reduction revokes the removed member and retains history; revoked users lose access", async () => {
  const { id } = await createMessagingRoom(
    db,
    f.claimant,
    { kind: "group", name: "Project", members: [f.head.userId] },
    key(),
  );
  await send(id, "History");
  await db.batch([
    db.prepare("DELETE FROM messaging_room_members WHERE room_id=? AND user_id=?")
      .bind(id, f.head.userId),
    db.prepare("INSERT INTO messaging_room_members(room_id,user_id) VALUES(?,?)")
      .bind(id, f.reviewer.userId),
  ]);
  expect((await messagingRoom(db, f.reviewer, id)).last_seq).toBe(1);
  expect(await persistedMessageBodies(id)).toEqual(["History"]);
  await expect(messagingRoom(db, f.head, id)).rejects.toMatchObject({
    status: 404,
  });
  await db
    .prepare("UPDATE assignments SET revoked_at=1 WHERE user_id=?")
    .bind(f.reviewer.userId)
    .run();
  await expect(messagingRoom(db, f.reviewer, id)).rejects.toMatchObject({
    status: 404,
  });
});
it("creates General and isolates private channels; team removal also clears private membership", async () => {
  const t = await seedMessagingTeam(
    db,
    f.claimant,
    { name: "Engineering", members: [f.head.userId, f.reviewer.userId] },
    key(),
  );
  expect((await messagingRoom(db, f.head, t.roomId)).name).toBe(
    "General",
  );
  const channel = await createMessagingChannel(
    db,
    f.claimant,
    t.id,
    { name: "Planning", private: true, members: [f.head.userId] },
    key(),
  );
  await send(channel.id, "Private");
  await expect(
    messagingRoom(db, f.reviewer, channel.id),
  ).rejects.toMatchObject({ status: 404 });
  await expect(
    createMessagingChannel(
      db,
      f.head,
      t.id,
      { name: "No", private: false, members: [] },
      key(),
    ),
  ).rejects.toMatchObject({ status: 403 });
  await db.batch([
    db.prepare("DELETE FROM messaging_team_members WHERE team_id=? AND user_id=?")
      .bind(t.id, f.head.userId),
    db.prepare("DELETE FROM messaging_room_members WHERE room_id=? AND user_id=?")
      .bind(channel.id, f.head.userId),
  ]);
  await expect(messagingRoom(db, f.head, channel.id)).rejects.toMatchObject({
    status: 404,
  });
  await expect(messagingRoom(db, f.head, t.roomId)).rejects.toMatchObject({
    status: 404,
  });
  await db.prepare("INSERT INTO messaging_team_members(team_id,user_id) VALUES(?,?)")
    .bind(t.id, f.head.userId)
    .run();
  await expect(messagingRoom(db, f.head, channel.id)).rejects.toMatchObject({
    status: 404,
  });
  await db.prepare("INSERT INTO messaging_room_members(room_id,user_id) VALUES(?,?)")
    .bind(channel.id, f.head.userId)
    .run();
  expect((await messagingRoom(db, f.head, channel.id)).last_seq).toBe(1);
  expect(await persistedMessageBodies(channel.id)).toEqual(["Private"]);
});
it("keeps draft files private, binds attachments once, and revokes downloads with membership", async () => {
  // The download audience is asserted by the signed native Messaging file fixture.
  const previousGate = process.env.ERPX_ATTACHMENTS_V2;
  const previousReadOnly = process.env.ERPX_ATTACHMENTS_READ_ONLY;
  process.env.ERPX_ATTACHMENTS_V2 = "false";
  delete process.env.ERPX_ATTACHMENTS_READ_ONLY;
  const t = await seedMessagingTeam(
    db,
    f.claimant,
    { name: "Files", members: [f.head.userId] },
    key(),
  );
  const id = key(),
    input = { id, name: "notes.csv", type: "text/csv" as const };
  const upload = () =>
    uploadMessagingFile(
      db,
      env.H001_FILES,
      f.claimant,
      t.roomId,
      input,
      new Request("http://localhost/upload", {
        method: "PUT",
        body: "a,b\n1,2",
      }),
    );
  const completed = await upload();
  expect(completed).toMatchObject({ state: "available" });
  expect(
    await db
      .prepare("SELECT source_state FROM attachments WHERE id=?")
      .bind(completed.sourceId)
      .first("source_state"),
  ).toBe("available");
  await upload();
  await expect(
    send(t.roomId, "Stolen", f.head, key(), [id]),
  ).rejects.toMatchObject({ status: 409 });
  await send(t.roomId, "", f.claimant, key(), [id]);
  expect(await db.prepare("SELECT message_id FROM messaging_files WHERE id=?")
    .bind(id).first("message_id")).toEqual(expect.any(String));
  const objectKey = await db.prepare("SELECT object_key FROM attachments WHERE id=?")
    .bind(completed.sourceId).first<string>("object_key");
  expect(objectKey).toEqual(expect.any(String));
  expect(await (await env.H001_FILES.get(objectKey!))?.text()).toBe(
    "a,b\n1,2",
  );
  await expect(
    send(t.roomId, "Again", f.claimant, key(), [id]),
  ).rejects.toMatchObject({ status: 409 });
  await db.prepare("DELETE FROM messaging_team_members WHERE team_id=? AND user_id=?")
    .bind(t.id, f.head.userId)
    .run();
  await expect(
    uploadMessagingFile(
      db,
      env.H001_FILES,
      f.head,
      t.roomId,
      { ...input, id: key() },
      new Request("http://localhost/upload", { method: "PUT", body: "a,b" }),
    ),
  ).rejects.toMatchObject({ status: 404 });
  if (previousGate === undefined) delete process.env.ERPX_ATTACHMENTS_V2;
  else process.env.ERPX_ATTACHMENTS_V2 = previousGate;
  if (previousReadOnly === undefined)
    delete process.env.ERPX_ATTACHMENTS_READ_ONLY;
  else process.env.ERPX_ATTACHMENTS_READ_ONLY = previousReadOnly;
});

it("blocks message file intake without mutating rows in rollback mode", async () => {
  const previousGate = process.env.ERPX_ATTACHMENTS_V2;
  const previousReadOnly = process.env.ERPX_ATTACHMENTS_READ_ONLY;
  const { id } = await direct();
  const beforeFiles = Number(
    await db.prepare("SELECT count(*) FROM messaging_files").first("count"),
  );
  const beforeSources = Number(
    await db.prepare("SELECT count(*) FROM attachments").first("count"),
  );
  process.env.ERPX_ATTACHMENTS_V2 = "false";
  process.env.ERPX_ATTACHMENTS_READ_ONLY = "true";
  try {
    await expect(
      uploadMessagingFile(
        db,
        env.H001_FILES,
        f.claimant,
        id,
        { id: key(), name: "blocked.csv", type: "text/csv" },
        new Request("http://localhost/upload", {
          method: "PUT",
          body: "a,b\n1,2",
        }),
      ),
    ).rejects.toMatchObject({ status: 503, code: "ATTACHMENTS_READ_ONLY" });
    expect(
      Number(await db.prepare("SELECT count(*) FROM messaging_files").first("count")),
    ).toBe(beforeFiles);
    expect(
      Number(await db.prepare("SELECT count(*) FROM attachments").first("count")),
    ).toBe(beforeSources);
  } finally {
    if (previousGate === undefined) delete process.env.ERPX_ATTACHMENTS_V2;
    else process.env.ERPX_ATTACHMENTS_V2 = previousGate;
    if (previousReadOnly === undefined)
      delete process.env.ERPX_ATTACHMENTS_READ_ONLY;
    else process.env.ERPX_ATTACHMENTS_READ_ONLY = previousReadOnly;
  }
});
it("rejects invalid content, oversize files, nonexistent and other-company recipients", async () => {
  const { id } = await direct();
  expect(() => messageSchema.parse({ body: " " })).toThrow();
  expect(() => messageSchema.parse({ body: "x".repeat(5001) })).toThrow();
  expect(() =>
    messageSchema.parse({ body: "", files: Array.from({ length: 10 }, key) }),
  ).not.toThrow();
  expect(() =>
    messageSchema.parse({ body: "", files: Array.from({ length: 11 }, key) }),
  ).toThrow();
  await expect(
    uploadMessagingFile(
      db,
      env.H001_FILES,
      f.claimant,
      id,
      { id: key(), name: "fake.png", type: "image/png" },
      new Request("http://localhost/upload", {
        method: "PUT",
        body: "not a png",
      }),
    ),
  ).rejects.toMatchObject({ status: 422 });
  await expect(
    uploadMessagingFile(
      db,
      env.H001_FILES,
      f.claimant,
      id,
      { id: key(), name: "big.csv", type: "text/csv" },
      new Request("http://localhost/upload", {
        method: "PUT",
        headers: { "content-length": String(11 * 1024 * 1024) },
        body: "abc",
      }),
    ),
  ).rejects.toMatchObject({ status: 422 });
  await expect(
    createMessagingRoom(
      db,
      f.claimant,
      { kind: "direct", name: "", members: ["nonexistent"] },
      key(),
    ),
  ).rejects.toMatchObject({ status: 422 });
  await db
    .prepare("UPDATE assignments SET company_id=? WHERE user_id=?")
    .bind("other", f.reviewer.userId)
    .run();
  await expect(
    createMessagingRoom(
      db,
      f.claimant,
      { kind: "direct", name: "", members: [f.reviewer.userId] },
      key(),
    ),
  ).rejects.toMatchObject({ status: 409 });
});


async function messagesGrant(packageId:'work'|'work-messages',state:'active'|'draining'='active'){
 const previous=(await readCompanyPackageGrants(db,f.company)).find(row=>row.packageId===packageId);return packageGrantStore(db,{authorize:async()=>({userId:'isolated-messages-provider'}),obligations:async()=>{throw Error('MESSAGES_TEST_CANNOT_FABRICATE_WITHDRAWAL_ZERO');}}).apply({expectedVersion:previous?.version??0,idempotencyKey:key(),grant:{companyId:f.company,packageId,packageVersion:1,state,startsAt:0,endsAt:null,version:(previous?.version??0)+1,reason:'Actual original Messages owner fixture',evidence:'test:messages-owned-boundary'}});
}
it('purchasedMessages keeps the independent account picker and original module-empty conversations but requires actual Messages purchase for intake and current history',async()=>{
 const old=await direct();await send(old.id,'Retained original conversation');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');expect(f.claimant.modules).toEqual([]);expect((await messagingPeople(db,f.claimant)).map(row=>row.id)).toContain(f.head.userId);expect(await messagingPurchaseControls(db,f.claimant)).toMatchObject({newWork:false,history:false});await expect(messagingRoom(db,f.claimant,old.id)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});await expect(direct()).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});
 await messagesGrant('work');await messagesGrant('work-messages');expect(await messagingPurchaseControls(db,f.claimant)).toMatchObject({newWork:true,history:true});expect(await persistedMessageBodies(old.id)).toEqual(['Retained original conversation']);const messageKey=key(),input=messageSchema.parse({body:'Original exact Messages submission'}),result=await sendMessagingMessage(db,f.claimant,old.id,input,messageKey);await messagesGrant('work-messages','draining');await expect(send(old.id,'New draining communication')).rejects.toMatchObject({code:'PACKAGE_DRAINING'});expect(await sendMessagingMessage(db,f.claimant,old.id,input,messageKey)).toEqual(result);expect(await messagingPurchaseControls(db,f.claimant)).toMatchObject({newWork:false,history:true});expect(await persistedMessageBodies(old.id)).toContain(input.body);await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(f.claimant.assignmentId).run();await expect(sendMessagingMessage(db,f.claimant,old.id,input,messageKey)).rejects.toMatchObject({code:'QUEUED_AUTHORITY_CHANGED'});
});
it('purchasedMessages keeps settle-existing while draining and a seeded membership reduction revokes access',async()=>{
 await messagesGrant('work');await messagesGrant('work-messages');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');const group=await createMessagingRoom(db,f.claimant,{kind:'group',name:'Retained group',members:[f.head.userId,f.owner.userId]},key());await messagesGrant('work-messages','draining');await db.prepare('DELETE FROM messaging_room_members WHERE room_id=? AND user_id=?').bind(group.id,f.owner.userId).run();await expect(messagingRoom(db,f.owner,group.id)).rejects.toMatchObject({code:'CHAT_NOT_FOUND'});expect(await messagingPurchaseControls(db,f.claimant)).toMatchObject({newWork:false,settleExisting:true,history:true});
});
it('purchasedMessages rolls complete messages back after deferred original source or current actor changes before unchanged retry',async()=>{
 await messagesGrant('work');await messagesGrant('work-messages');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');const room=await direct();for(const kind of ['source','iam'] as const){const command=key(),body=messageSchema.parse({body:`Original private deferred ${kind} proof`}),fault=`message_final_${key().replaceAll('-','')}`,effect=kind==='source'?`DELETE FROM messaging_room_members WHERE room_id='${room.id}' AND user_id='${f.claimant.userId}'`:`UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${f.claimant.assignmentId}'`;await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN ${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON command_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}()`);try{await expect(sendMessagingMessage(db,f.claimant,room.id,body,command)).rejects.toMatchObject({code:kind==='source'?'MESSAGING_SOURCE_CHANGED':'QUEUED_AUTHORITY_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${fault} ON command_receipts;DROP FUNCTION ${fault}()`);}expect(await db.prepare('SELECT 1 FROM messaging_messages WHERE id=?').bind(`message-${command}`).first()).toBeNull();expect(await db.prepare('SELECT 1 FROM command_receipts WHERE command_id=?').bind(command).first()).toBeNull();expect(await db.prepare('SELECT revoked_at FROM assignments WHERE id=?').bind(f.claimant.assignmentId).first('revoked_at')).toBeNull();const saved=await sendMessagingMessage(db,f.claimant,room.id,body,command);expect(await sendMessagingMessage(db,f.claimant,room.id,body,command)).toEqual(saved);}
});


it('purchasedMessages uploads and binds actual private CSV bytes in the original owner unit and retains exact upload and send history while draining',async()=>{
 await messagesGrant('work');await messagesGrant('work-messages');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');const room=await direct(),id=key(),input={id,name:'original.csv',type:'text/csv' as const},upload=()=>uploadMessagingFile(db,env.H001_FILES,f.claimant,room.id,input,new Request('http://localhost/upload',{method:'PUT',body:'a,b\n1,2'})),original=await upload(),messageKey=key(),body=messageSchema.parse({body:'Original captured CSV delivery',files:[id]}),message=await sendMessagingMessage(db,f.claimant,room.id,body,messageKey);await db.prepare('UPDATE attachments SET legal_hold=1 WHERE id=?').bind(original.sourceId).run();await messagesGrant('work-messages','draining');expect(await upload()).toEqual(original);expect(await sendMessagingMessage(db,f.claimant,room.id,body,messageKey)).toEqual(message);await expect(uploadMessagingFile(db,env.H001_FILES,f.claimant,room.id,{...input,id:key()},new Request('http://localhost/upload',{method:'PUT',body:'a,b\n3,4'}))).rejects.toMatchObject({code:'PACKAGE_DRAINING'});expect(await db.prepare('SELECT legal_hold,revoked_at FROM attachments WHERE id=?').bind(original.sourceId).first()).toEqual({legal_hold:1,revoked_at:null});
});

it('purchasedMessages removes only newly written unreferenced upload objects after late original owner authority rolls the complete upload back',async()=>{
 await messagesGrant('work');await messagesGrant('work-messages');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');const room=await direct(),id=key(),command=`chat-upload-${id}`,fault=`message_upload_${key().replaceAll('-','')}`,written:string[]=[],files:FileStore={put:async(...args)=>{const result=await env.H001_FILES.put(...args);if(result)written.push(result.key);return result;},get:(...args)=>env.H001_FILES.get(...args),head:(...args)=>env.H001_FILES.head(...args),delete:(...args)=>env.H001_FILES.delete(...args),list:(...args)=>env.H001_FILES.list(...args)};await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${f.claimant.assignmentId}';RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON command_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}()`);try{await expect(uploadMessagingFile(db,files,f.claimant,room.id,{id,name:'owned-rollback.csv',type:'text/csv'},new Request('http://localhost/upload',{method:'PUT',body:'owned,rollback\nno,orphan'}))).rejects.toMatchObject({code:'CONFLICT'});}finally{await db.exec(`DROP TRIGGER ${fault} ON command_receipts;DROP FUNCTION ${fault}()`);}expect(written.length).toBeGreaterThan(0);expect(await db.prepare('SELECT 1 FROM messaging_files WHERE id=?').bind(id).first()).toBeNull();expect(await db.prepare('SELECT 1 FROM command_receipts WHERE command_id=?').bind(command).first()).toBeNull();for(const objectKey of written)expect(await env.H001_FILES.head(objectKey)).toBeNull();expect(await db.prepare('SELECT revoked_at,version FROM assignments WHERE id=?').bind(f.claimant.assignmentId).first()).toEqual({revoked_at:null,version:1});const input={id,name:'owned-rollback.csv',type:'text/csv' as const},retry=await uploadMessagingFile(db,env.H001_FILES,f.claimant,room.id,input,new Request('http://localhost/upload',{method:'PUT',body:'owned,rollback\nno,orphan'}));expect(await uploadMessagingFile(db,env.H001_FILES,f.claimant,room.id,input,new Request('http://localhost/upload',{method:'PUT',body:'owned,rollback\nno,orphan'}))).toEqual(retry);
});
it('purchasedMessages retains a preexisting create-only object when the complete upload fails without proof that this owner created its bytes',async()=>{
 await messagesGrant('work');await messagesGrant('work-messages');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');const room=await direct(),id=key(),command=`chat-upload-${id}`,fault=`message_prior_object_${key().replaceAll('-','')}`,existing:string[]=[],files:FileStore={put:async(...args)=>{const result=await env.H001_FILES.put(...args);if(result)existing.push(result.key);return null;},get:(...args)=>env.H001_FILES.get(...args),head:(...args)=>env.H001_FILES.head(...args),delete:(...args)=>env.H001_FILES.delete(...args),list:(...args)=>env.H001_FILES.list(...args)};await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${f.claimant.assignmentId}';RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON command_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}()`);try{await expect(uploadMessagingFile(db,files,f.claimant,room.id,{id,name:'prior-object.csv',type:'text/csv'},new Request('http://localhost/upload',{method:'PUT',body:'preexisting,bytes\nretain,unknown'}))).rejects.toMatchObject({code:'CONFLICT'});}finally{await db.exec(`DROP TRIGGER ${fault} ON command_receipts;DROP FUNCTION ${fault}()`);}expect(existing.length).toBeGreaterThan(0);for(const objectKey of existing)expect(await (await env.H001_FILES.get(objectKey))?.text()).toBe('preexisting,bytes\nretain,unknown');expect(await db.prepare('SELECT 1 FROM messaging_files WHERE id=?').bind(id).first()).toBeNull();
});
it('keeps the new unsent upload draft with the independent purchase switch disabled and leaves withdrawal to the native command',async()=>{
 const room=await direct(),id=key(),uploaded=await uploadMessagingFile(db,env.H001_FILES,f.claimant,room.id,{id,name:'disabled-discard.csv',type:'text/csv'},new Request('http://localhost/upload',{method:'PUT',body:'disabled,atomic\noriginal,evidence'}));expect(await db.prepare('SELECT state FROM attachment_links WHERE id=?').bind(uploaded.attachmentLinkId).first('state')).toBe('draft');expect(await db.prepare("SELECT 1 FROM attachment_events WHERE link_id=? AND action='link.withdrawn'").bind(uploaded.attachmentLinkId).first()).toBeNull();
});
it('purchasedMessages observes actual generic Files message intake before any native messaging_files row and closes only its original explicit withdrawal',async()=>{
 await messagesGrant('work');await messagesGrant('work-messages');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_ATTACHMENTS_V2','true');const room=await direct(),set=await createAttachmentSet(db,f.claimant,{targetType:'messaging_room',targetId:room.id,componentKind:'message',componentRef:key(),purposeKey:'message_attachment',expectedTargetVersion:1},key()),bytes=new TextEncoder().encode('generic,message\nactual,evidence'),reserved=await reserveAttachmentFile(db,f.claimant,set.id,{filename:'generic-message.csv',mediaType:'text/csv',bytes:bytes.byteLength},key()),uploaded=await completeAttachmentUpload(db,env.H001_FILES,f.claimant,reserved.uploadIntentId,bytes.buffer);expect(await scanAttachmentNow(db,env.H001_FILES,uploaded.sourceId)).toBe('available');expect(await db.prepare('SELECT 1 FROM messaging_files WHERE attachment_link_id=?').bind(reserved.attachmentLinkId).first()).toBeNull();await messagesGrant('work-messages','draining');const scope={companyId:f.company,packageId:'work-messages',packageVersion:1},outstanding=()=>withOwnerPackageObligations(db,scope,tx=>ownerPackageObligations(db,tx,f.company,'work-messages'));expect(await outstanding()).toBe(1);await withdrawSeededAttachment(db,f.claimant,reserved.attachmentLinkId,'Explicitly discard this original generic message evidence',key());expect(await outstanding()).toBe(0);expect(await db.prepare('SELECT 1 FROM messaging_files WHERE attachment_link_id=?').bind(reserved.attachmentLinkId).first()).toBeNull();expect(await db.prepare('SELECT source_state FROM attachments WHERE id=?').bind(uploaded.sourceId).first('source_state')).toBe('available');
});
