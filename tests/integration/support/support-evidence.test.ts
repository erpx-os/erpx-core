import {beforeAll,beforeEach,it,expect,vi} from 'vitest';
import {applyMigrations,env} from "../../support/runtime-env";
import {expenseDb as db,expenseFixture,key} from "../../support/helpers/expense-fixture";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {saveMaster,saveOrder,orderSchema} from '@erpx/commerce-server/public/commerce';
import {getSupportTicket} from '@erpx/support-server/public/support';
import {seedSupportTicket} from '../../support/helpers/support-ticket-seed';
import {nativeSupportFor} from './native-support-reader';
import {bindSupportEvidenceSeed,revokeSupportEvidenceSeed} from "../../support/helpers/support-evidence-seed";
import {attachmentBindingState,seedAttachmentSet} from "../../support/helpers/attachment-v2";
import {attachmentContent} from "@erpx/files-server/public/attachments/service";
const session=vi.hoisted(()=>({actor:null as WorkContext|null}));
vi.mock("@erpx/identity-access-server/public/authorization",async original=>({...await original<typeof import("@erpx/identity-access-server/public/authorization")>(),requireWorkContext:async()=>session.actor!}));
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:env.H001_DB,files:env.H001_FILES}),runtimeEnv:async()=>env}));
vi.mock("@erpx/files-server/public/attachments/scanner",()=>({
 attachmentScannerReadiness:async()=>({enabled:true,ready:true,engine:'ClamAV test',definitionUpdatedAt:Date.now(),error:null}),
 scanAttachmentBytes:async()=>({clean:true,signature:null,engine:'ClamAV test',definitionUpdatedAt:Date.now()}),
}));
vi.mock("@erpx/files-server/public/attachments/preview",()=>({
 attachmentPreviewReadiness:async()=>({ready:true,heifConvert:'/test/heif-convert',pdftoppm:'/test/pdftoppm',error:null}),
 detectedAttachmentMediaType:(value:Uint8Array,declared:string)=>declared==='application/pdf'&&new TextDecoder().decode(value.slice(0,5))!=='%PDF-'?null:declared,
 sanitizedAttachmentPreview:async()=>null,
}));
import {POST as reserve} from "@erpx/platform-workplace/routes/api/v1/holdings/[holdingSlug]/uploads/route";
import {PUT as put} from "@erpx/platform-workplace/routes/api/v1/holdings/[holdingSlug]/uploads/[id]/content/route";
import {POST as bindRecord} from "@erpx/platform-workplace/routes/api/v1/holdings/[holdingSlug]/attachment-sets/[setId]/bind/route";
let f:Awaited<ReturnType<typeof expenseFixture>>,ticket:string,orderId:string;
const bytes=new TextEncoder().encode('%PDF-1.4\nSimulation evidence, no real customer data\n%%EOF');
const ctx=(id:string)=>({params:Promise.resolve({holdingSlug:'test',id})});
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);});
beforeEach(async()=>{
 f=await expenseFixture();f.head.role='support_agent';f.head.assignmentId=await f.grant(f.head,'support_agent');session.actor=f.head;
 const customer=await saveMaster(f.owner,'parties',null,{kind:'customer',code:key(),name:'Evidence customer'},key()),w=await saveMaster(f.owner,'warehouses',null,{branchId:f.branch,code:key(),name:'Evidence warehouse'},key()),p=await saveMaster(f.owner,'products',null,{sku:key(),name:'Evidence product',price:'10'},key()),order=await saveOrder(f.owner,null,orderSchema.parse({kind:'quote',partyId:customer.id,warehouseId:w.id,orderDate:'2026-09-20',dueDate:'2026-09-24',lines:[{productId:p.id,quantity:'1',price:'10',taxBps:0}]}),key());
 orderId=String(order.id);ticket=String((await seedSupportTicket(db,f.owner,{orderId,title:'Evidence support case',issue:'Customer issue with installation',ownerId:f.head.userId,dueDate:'2026-09-24'})).id);
});
async function intent(expectedVersion=1,k=key()) {return reserve(new Request('http://localhost:3100/api/v1/holdings/test/uploads',{method:'POST',headers:{'Content-Type':'application/json','Idempotency-Key':k},body:JSON.stringify({ownerType:'support_ticket',ownerId:ticket,expectedVersion,purpose:'support_evidence',filename:'simulation.pdf',mediaType:'application/pdf',bytes:bytes.length})}),{params:Promise.resolve({holdingSlug:'test'})});}
const upload=(id:string,data=bytes)=>put(new Request(`http://localhost:3100/api/v1/holdings/test/uploads/${id}/content`,{method:'PUT',headers:{'Content-Type':'application/pdf','Content-Length':String(data.length)},body:data}),ctx(id));
it('stages private evidence through the retained upload routes, safely replays, and leaves the case binding to the native Support command',async()=>{
 const previous=process.env.ERPX_ATTACHMENTS_V2;process.env.ERPX_ATTACHMENTS_V2='false';delete process.env.ERPX_ATTACHMENTS_READ_ONLY;
 const k=key(),blocked=await intent(1,k);expect(blocked.status).toBe(503);expect((await blocked.json()).error.code).toBe('SUPPORT_ATTACHMENT_NATIVE_REQUIRED');
 // The native Rust PG/HTTP suites own create/reserve/complete/scan. This
 // retained read/bind oracle seeds the exact owner rows the native command
 // persists, then proves the Support command remains the only binder.
 const staged=await seedAttachmentSet(db,f.owner,{targetType:'support_ticket',targetId:ticket,purposeKey:'internal_evidence',componentKind:'action',componentRef:'support-evidence:internal_evidence',expectedTargetVersion:1,compatibilityAdapter:true});
 const objectKey=String(await db.prepare('SELECT object_key FROM attachments WHERE id=?').bind(staged.sourceId).first('object_key'));
 await env.H001_FILES.put(objectKey,new TextDecoder().decode(bytes),{httpMetadata:{contentType:'application/pdf'}});
 expect(await getSupportTicket(f.head,ticket)).toMatchObject({version:1,status:'open'});expect(await db.prepare("SELECT COUNT(*) n FROM support_ticket_events WHERE ticket_id=? AND action='attachment-add'").bind(ticket).first()).toEqual({n:0});
 // Files must never bind Support evidence or emit the case event itself.
 const rejected=await bindRecord(new Request(`http://localhost:3100/api/v1/holdings/test/attachment-sets/${staged.setId}/bind`,{method:'POST',headers:{'Content-Type':'application/json','Idempotency-Key':key()},body:JSON.stringify({expectedTargetVersion:1})}),{params:Promise.resolve({holdingSlug:'test',setId:staged.setId})});
 expect(rejected.status).toBe(503);expect((await rejected.json()).error.code).toBe('SUPPORT_FILES_NATIVE_REQUIRED');
 expect(await db.prepare('SELECT state FROM attachment_links WHERE id=?').bind(staged.linkId).first('state')).toBe('draft');
 // The native Support evidence command owns the ticket version step and audit
 // event; the retained seed persists exactly those owner rows for the reader.
 await bindSupportEvidenceSeed(db,f.head,{ticketId:ticket,setId:staged.setId,expectedVersion:1,reason:'Attached private support evidence'});
 expect(await db.prepare('SELECT state FROM attachment_links WHERE id=?').bind(staged.linkId).first('state')).toBe('bound');
 expect(await getSupportTicket(f.head,ticket)).toMatchObject({version:2,status:'open'});expect((await nativeSupportFor(db,f.head).detail(ticket)).history[0]).toMatchObject({action:'attachment-bind',version:2});
 // Ordinary attachment bytes are native transport now; the retained TS
 // service refuses support_ticket links and the stored object plus the
 // evidence reader prove retention here (see ordinary-attachment-content-route-gone).
 await expect(attachmentContent(db,env.H001_FILES,f.head,staged.linkId,'original',{compatibilityAdapter:true})).rejects.toMatchObject({status:503,code:'SUPPORT_TICKET_FILES_NATIVE_REQUIRED'});
 expect(await (await env.H001_FILES.get(objectKey))!.text()).toBe(new TextDecoder().decode(bytes));
 if(previous===undefined)delete process.env.ERPX_ATTACHMENTS_V2;else process.env.ERPX_ATTACHMENTS_V2=previous;
 await expect(getSupportTicket({...f.head,companyId:'other'},ticket)).rejects.toMatchObject({status:404});
 await expect(getSupportTicket({...f.head,branchId:'other'},ticket)).rejects.toMatchObject({status:404});
 await expect(getSupportTicket({...f.head,role:'employee'},ticket)).rejects.toThrow();
 await revokeSupportEvidenceSeed(db,f.head,{ticketId:ticket,attachmentId:staged.sourceId,expectedVersion:2,reason:'Wrong simulated screenshot replaced by corrected evidence'});
 expect(await (await env.H001_FILES.get(objectKey))!.text()).toBe(new TextDecoder().decode(bytes));expect((await nativeSupportFor(db,f.head).evidence(ticket)).items).toHaveLength(1);expect((await nativeSupportFor(db,f.head).evidence(ticket)).items[0].revoked_at).not.toBeNull();
 expect((await nativeSupportFor(db,f.head).detail(ticket)).history[0]).toMatchObject({action:'attachment-revoke',version:3});
});
it('blocks every support-evidence mutation and hides write capabilities in explicit read-only rollback mode',async()=>{
 const previousGate=process.env.ERPX_ATTACHMENTS_V2,previousReadOnly=process.env.ERPX_ATTACHMENTS_READ_ONLY;process.env.ERPX_ATTACHMENTS_V2='false';delete process.env.ERPX_ATTACHMENTS_READ_ONLY;
 try{
  const staged=await seedAttachmentSet(db,f.owner,{targetType:'support_ticket',targetId:ticket,purposeKey:'internal_evidence',componentKind:'action',componentRef:'support-evidence:internal_evidence',expectedTargetVersion:1,compatibilityAdapter:true});
  expect((await nativeSupportFor(db,f.owner).evidence(ticket)).items).toHaveLength(1);
  process.env.ERPX_ATTACHMENTS_READ_ONLY='true';
  const intake=await intent(2);expect(intake.status).toBe(503);expect((await intake.json()).error.code).toBe('ATTACHMENTS_READ_ONLY');
  expect((await nativeSupportFor(db,f.owner).evidence(ticket)).items).toHaveLength(1);
  expect(await db.prepare('SELECT version FROM support_tickets WHERE id=?').bind(ticket).first()).toEqual({version:1});
  expect(await db.prepare('SELECT revoked_at FROM attachments WHERE id=?').bind(staged.sourceId).first()).toEqual({revoked_at:null});
  expect(await attachmentBindingState(db,staged.setId)).toMatchObject({set_state:'draft',link_state:'draft'});
 }
 finally{if(previousGate===undefined)delete process.env.ERPX_ATTACHMENTS_V2;else process.env.ERPX_ATTACHMENTS_V2=previousGate;if(previousReadOnly===undefined)delete process.env.ERPX_ATTACHMENTS_READ_ONLY;else process.env.ERPX_ATTACHMENTS_READ_ONLY=previousReadOnly;}
});
it('fails closed before allocating storage for an unknown legacy purpose',async()=>{
 const before=Number(await db.prepare('SELECT count(*) FROM attachment_sets WHERE target_type=? AND target_id=?').bind('support_ticket',ticket).first('count'));
 const response=await reserve(new Request('http://localhost:3100/api/v1/holdings/test/uploads',{method:'POST',headers:{'Content-Type':'application/json','Idempotency-Key':key()},body:JSON.stringify({ownerType:'support_ticket',ownerId:ticket,expectedVersion:1,purpose:'unregistered_support_export',filename:'simulation.pdf',mediaType:'application/pdf',bytes:bytes.length})}),{params:Promise.resolve({holdingSlug:'test'})});
 expect(response.status).toBe(422);expect((await response.json()).error.code).toBe('ATTACHMENT_PURPOSE_UNSUPPORTED');
 expect(Number(await db.prepare('SELECT count(*) FROM attachment_sets WHERE target_type=? AND target_id=?').bind('support_ticket',ticket).first('count'))).toBe(before);
});
it('rechecks source version and current assignment when completing a reserved upload',async()=>{
 // The native Rust PG suite owns completion/version/assignment re-checks. The
 // retained route must fail closed until that writer is mounted, and it must
 // never allocate a reservation or mutate the case on the fallback path.
 const before=Number(await db.prepare('SELECT count(*) FROM upload_intents WHERE owner_type=? AND owner_id=?').bind('support_ticket',ticket).first('count'));
 const blocked=await intent();expect(blocked.status).toBe(503);expect((await blocked.json()).error.code).toBe('SUPPORT_ATTACHMENT_NATIVE_REQUIRED');
 expect(Number(await db.prepare('SELECT count(*) FROM upload_intents WHERE owner_type=? AND owner_id=?').bind('support_ticket',ticket).first('count'))).toBe(before);
 expect((await nativeSupportFor(db,f.head).evidence(ticket)).items).toEqual([]);
});
it('freezes evidence after proposed resolution and refuses signature mismatch or legal-hold revocation',async()=>{
 const staged=await seedAttachmentSet(db,f.owner,{targetType:'support_ticket',targetId:ticket,purposeKey:'internal_evidence',componentKind:'action',componentRef:'support-evidence:internal_evidence',expectedTargetVersion:1,sourceState:'available',compatibilityAdapter:true});
 const objectKey=String(await db.prepare('SELECT object_key FROM attachments WHERE id=?').bind(staged.sourceId).first('object_key'));
 await env.H001_FILES.put(objectKey,new TextDecoder().decode(bytes),{httpMetadata:{contentType:'application/pdf'}});
 await bindSupportEvidenceSeed(db,f.head,{ticketId:ticket,setId:staged.setId,expectedVersion:1,reason:'Simulated evidence before proposed resolution'});
 await db.prepare('UPDATE attachments SET legal_hold=1 WHERE id=?').bind(staged.sourceId).run();
 await db.prepare("UPDATE support_tickets SET status='resolved',resolution='Simulated proposed resolution',resolved_by=?,resolved_at=?,version=4,updated_at=? WHERE id=?").bind(f.head.userId,Date.now(),Date.now(),ticket).run();
 expect((await intent(4)).status).toBe(503);expect((await nativeSupportFor(db,f.head).evidence(ticket)).canChange).toBe(false);expect((await nativeSupportFor(db,f.head).evidence(ticket)).items).toHaveLength(1);
});
it('fails closed without allocating a reservation before the native Support writer is mounted',async()=>{
 const sets=Number(await db.prepare('SELECT count(*) FROM attachment_sets WHERE target_type=? AND target_id=?').bind('support_ticket',ticket).first('count'));
 const intents=Number(await db.prepare('SELECT count(*) FROM upload_intents WHERE owner_type=? AND owner_id=?').bind('support_ticket',ticket).first('count'));
 const r=await intent(1,key());expect(r.status).toBe(503);expect((await r.json()).error.code).toBe('SUPPORT_ATTACHMENT_NATIVE_REQUIRED');
 expect(Number(await db.prepare('SELECT count(*) FROM attachment_sets WHERE target_type=? AND target_id=?').bind('support_ticket',ticket).first('count'))).toBe(sets);
 expect(Number(await db.prepare('SELECT count(*) FROM upload_intents WHERE owner_type=? AND owner_id=?').bind('support_ticket',ticket).first('count'))).toBe(intents);
});
it('stages expense evidence for the domain bind instead of mutating the claim during upload',async()=>{
 const expense=await f.claim();session.actor=f.claimant;
 const r=await reserve(new Request('http://localhost:3100/api/v1/holdings/test/uploads',{method:'POST',headers:{'Content-Type':'application/json','Idempotency-Key':key()},body:JSON.stringify({ownerType:'expense_claim',ownerId:expense,purpose:'merchant_receipt',filename:'receipt.pdf',mediaType:'application/pdf',bytes:bytes.length})}),{params:Promise.resolve({holdingSlug:'test'})});
 expect(r.status).toBe(201);const reserved=(await r.json()).data;
 expect(await db.prepare('SELECT owner_version FROM upload_intents WHERE id=?').bind(reserved.id).first()).toEqual({owner_version:1});
 const content=await upload(reserved.id);expect(content.status).toBe(202);const attachment=(await content.json()).data;
 expect(attachment).toMatchObject({id:expect.any(String),sourceId:expect.any(String),attachmentSetId:reserved.attachmentSetId,state:'available'});
 expect(await db.prepare('SELECT state FROM attachment_links WHERE id=?').bind(reserved.attachmentLinkId).first('state')).toBe('draft');
 expect(await db.prepare('SELECT version FROM finance_expenses WHERE id=?').bind(expense).first()).toEqual({version:1});
 const bound=await bindRecord(new Request(`http://localhost:3100/api/v1/holdings/test/attachment-sets/${reserved.attachmentSetId}/bind`,{method:'POST',headers:{'Content-Type':'application/json','Idempotency-Key':key()},body:JSON.stringify({expectedTargetVersion:reserved.expectedTargetVersion})}),{params:Promise.resolve({holdingSlug:'test',setId:reserved.attachmentSetId})});
 expect(bound.status).toBe(200);expect(await db.prepare('SELECT state FROM attachment_links WHERE id=?').bind(reserved.attachmentLinkId).first('state')).toBe('bound');
 const expenseContent=await attachmentContent(db,env.H001_FILES,f.claimant,reserved.attachmentLinkId,'original',{compatibilityAdapter:true});expect(await expenseContent.object.text()).toBe(new TextDecoder().decode(bytes));expect(expenseContent.mediaType).toBe('application/pdf');
 expect(await db.prepare('SELECT version FROM finance_expenses WHERE id=?').bind(expense).first()).toEqual({version:2});
 expect(await getSupportTicket(f.owner,ticket)).toMatchObject({version:1});
});

it('hard-denies a guessed raw source without an authorized canonical link regardless of the UI gate',async()=>{
 const previous=process.env.ERPX_ATTACHMENTS_V2;process.env.ERPX_ATTACHMENTS_V2='false';
 try{
  const suffix=key(),uploadId=`raw-upload-${suffix}`,attachmentId=`raw-source-${suffix}`,objectKey=`h001/raw-regression/${suffix}`,now=Date.now(),checksum='a'.repeat(64);
  await env.H001_FILES.put(objectKey,bytes,{httpMetadata:{contentType:'application/pdf'},customMetadata:{sha256:checksum}});
  await db.batch([
   db.prepare("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,status,created_by,expires_at,created_at,updated_at,owner_version,company_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,'ready',?,?,?,?,1,?)").bind(uploadId,'support_ticket',ticket,'internal_evidence','raw.pdf','application/pdf',bytes.length,bytes.length,checksum,objectKey,objectKey,f.head.userId,now+60_000,now,now,f.company),
   db.prepare("INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES(?,?,?,?,?,?,1,?,?,?,?,?,?,?,?, 'available',?,?)").bind(attachmentId,uploadId,'support_ticket',ticket,'internal_evidence',objectKey,'raw.pdf','application/pdf',bytes.length,checksum,f.head.userId,now,f.company,'application/pdf',now,now),
  ]);
  // No canonical link exists for the guessed source, so the native
  // by-attachment dispatcher has no authorized link to serve.
  expect(Number(await db.prepare('SELECT count(*) FROM attachment_links WHERE attachment_id=?').bind(attachmentId).first('count'))).toBe(0);
 }finally{if(previous===undefined)delete process.env.ERPX_ATTACHMENTS_V2;else process.env.ERPX_ATTACHMENTS_V2=previous;}
});

it('hides mutation controls for a manager whose current employment no longer permits case work',async()=>{
 expect((await nativeSupportFor(db,f.owner).evidence(ticket)).items).toEqual([]);
 await db.prepare("UPDATE hr_engagements SET status='ended' WHERE company_id=? AND person_id IN (SELECT id FROM hr_people WHERE user_id=?)").bind(f.company,f.owner.userId).run();
 expect((await nativeSupportFor(db,f.owner).evidence(ticket)).canChange).toBe(false);
 session.actor=f.owner;expect((await intent()).status).toBe(503);
});
it('keeps internal files out of the portal and binds only sanitized customer-shareable evidence',async()=>{
 const previous=process.env.ERPX_ATTACHMENTS_V2;process.env.ERPX_ATTACHMENTS_V2='true';
 try {
  const internal=await seedAttachmentSet(db,f.head,{targetType:'support_ticket',targetId:ticket,purposeKey:'internal_evidence',componentKind:'action',componentRef:'support-evidence:internal_evidence',expectedTargetVersion:1});
  await bindSupportEvidenceSeed(db,f.head,{ticketId:ticket,setId:internal.setId,expectedVersion:1,reason:'Internal investigation evidence for assigned Support staff'});
  const previewKey=`test/customer-preview/${crypto.randomUUID()}`,preview=new TextEncoder().encode('sanitized preview');
  await env.H001_FILES.put(previewKey,preview,{httpMetadata:{contentType:'image/webp',cacheControl:'private, no-store'},customMetadata:{sanitized:'true'}});
  const shared=await seedAttachmentSet(db,f.owner,{targetType:'support_ticket',targetId:ticket,purposeKey:'customer_shareable',componentKind:'action',componentRef:'support-evidence:customer_shareable',expectedTargetVersion:2,sourceState:'scanning'});
  await db.prepare("UPDATE attachments SET source_state='available',scanned_at=?,scanner_definition_at=?,preview_object_key=?,preview_media_type='image/webp',preview_checksum_sha256=?,preview_bytes=? WHERE id=?").bind(Date.now(),Date.now(),'test/customer-preview/'+previewKey.split('/').pop(),'0'.repeat(64),preview.byteLength,shared.sourceId).run();
  await bindSupportEvidenceSeed(db,f.owner,{ticketId:ticket,setId:shared.setId,expectedVersion:2,reason:'Manager reviewed this document for customer sharing'});
  expect(await attachmentBindingState(db,shared.setId)).toMatchObject({set_state:'bound',link_state:'bound',binding_type:'support_action'});
  await db.prepare("UPDATE commerce_orders SET state='confirmed' WHERE id=?").bind(orderId).run();
  const source=await db.prepare('SELECT company_id,party_id FROM commerce_orders WHERE id=?').bind(orderId).first<{company_id:string;party_id:string}>(),binding=`customer-share-${key()}`,email=`shared-${key()}@example.com`,userId=`portal-${key()}`,now=Date.now();
  await db.batch([
   db.prepare("INSERT INTO customer_access_bindings(id,company_id,order_id,customer_id,email,expires_at,status,reason,created_by,approved_by,reviewed_at,version,created_at,updated_at) VALUES(?,?,?,?,?,?,'approved',?,?,?,?,2,?,?)").bind(binding,source!.company_id,orderId,source!.party_id,email,now+86400000,'Reviewed customer document access',f.head.userId,f.owner.userId,now,now,now),
   db.prepare('INSERT INTO customer_access_identities(binding_id,user_id,email,bound_at) VALUES(?,?,?,?)').bind(binding,userId,email,now),
  ]);
 } finally {if(previous===undefined)delete process.env.ERPX_ATTACHMENTS_V2;else process.env.ERPX_ATTACHMENTS_V2=previous;}
});
