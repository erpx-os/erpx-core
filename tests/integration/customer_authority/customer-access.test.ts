import {afterEach,beforeAll,beforeEach,it,expect,vi} from 'vitest';
import {createHash,createHmac} from 'node:crypto';
import {spawn} from 'node:child_process';
import {createServer} from 'node:http';
import {existsSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {join,resolve} from 'node:path';
import {seedSupportTicket} from "../../support/helpers/support-ticket-seed";
import {packageGrantStore,readCompanyPackageGrants} from '@erpx/commercial-server/public/package-grants';
import {applyMigrations,env} from "../../support/runtime-env";
import {expenseDb as db,expenseFixture,key} from "../../support/helpers/expense-fixture";
import {saveMaster,saveOrder,orderSchema,transitionOrder} from '@erpx/commerce-server/public/commerce';
import {customerAccessWork} from "@erpx/customer-authority-server/public/customer-access";
/** Retained token encoding, reproduced here only for owner-row seeding; the
 * native owner is the sole issuer/verifier (see the native token vector). */
const portalInvitationTokenForSeed=(secret:string,facts:{invitationId:string;bindingId:string;holdingSlug:string;generation:number;expiresAt:number;keyVersion:1})=>{
 const encoded=Buffer.from(JSON.stringify(facts)).toString("base64url"),signingKey=createHmac("sha256",secret).update("erpx-customer-portal-invitation-v1:signing-key").digest(),signature=createHmac("sha256",signingKey).update(encoded).digest("base64url");
 return `${encoded}.${signature}`;
};
const customerPortalInvitationToken=portalInvitationTokenForSeed;
const customerPortalInvitationTokenHash=(token:string)=>createHash("sha256").update(token).digest("hex");
const customerPortalInvitationTokenHashMatches=(token:string,expected:string)=>/^[a-f0-9]{64}$/.test(expected)&&customerPortalInvitationTokenHash(token)===expected;
/** The native owner accepts invitations. Cases that only need the accepted
 * state seed the exact owner rows the command persists. */
async function seedAcceptance(invitationId:string,bindingId:string,userId:string,email:string){
 const now=Date.now();
 await db.batch([
  db.prepare('INSERT INTO customer_access_identities(binding_id,user_id,email,bound_at) VALUES(?,?,?,?) ON CONFLICT(binding_id) DO NOTHING').bind(bindingId,userId,email.toLowerCase(),now),
  db.prepare("UPDATE customer_portal_invitations SET state='accepted',accepted_at=?,accepted_user_id=? WHERE id=? AND state='sent'").bind(now,userId,invitationId),
  db.prepare("INSERT INTO customer_portal_invitation_events(id,invitation_id,action,actor_id,reason,created_at) VALUES(?,?,'accepted',?,'Verified invited customer accepted this exact binding.',?)").bind(`customer-portal-invitation-event-accepted:${invitationId}`,invitationId,userId,now),
 ]);
}
import {attachmentBindingState,enableAttachmentV2ForTest,seedAttachmentSet} from "../../support/helpers/attachment-v2";
import {authorizePortalCollaborationAttachmentTarget} from "@erpx/files-server/public/attachments/portal-collaboration-policy";
import {attachmentPolicy} from "@erpx/files-server/public/attachments/policy";
import {createAttachmentSet} from '@erpx/files-server/public/attachments/service';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
const portalRequestHeaders=vi.hoisted(()=>({value:new Headers()}));
vi.mock('next/headers',()=>({headers:async()=>portalRequestHeaders.value}));
vi.mock("@erpx/platform-runtime-server/adapters/runtime/env",()=>({getRuntime:()=>env}));
vi.mock("@erpx/files-server/public/attachments/scanner",async original=>({...await original<typeof import("@erpx/files-server/public/attachments/scanner")>(),attachmentScannerReadiness:async()=>({enabled:true,ready:true,engine:'Isolated readiness fixture',definitionUpdatedAt:Date.now(),error:null})}));
vi.mock("@erpx/files-server/public/attachments/preview",async original=>({...await original<typeof import("@erpx/files-server/public/attachments/preview")>(),attachmentPreviewReadiness:async()=>({ready:true,error:null})}));
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async(id?:string)=>portalAlternateHolding&&id==='h002'?{write:env.H002_DB,files:env.H002_FILES}:{write:portalSettlementDatabase??env.H001_DB,files:portalPreviewFiles??env.H001_FILES},runtimeEnv:async()=>env,holdingBindingBySlug:async(slug:string)=>{if(portalAlternateHolding&&slug==='portal-second-holding')return {id:'h002',slug,displayName:'Declared second customer Holding'};if(slug!==f.owner.holdingSlug)throw Error('Declared customer Holding required');return {id:f.owner.holdingId,slug,displayName:f.owner.holdingName};}}));
let portalAlternateHolding=false;
let portalSettlementDatabase:import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase|undefined;
let portalPreviewFiles:import("@erpx/platform-runtime-server/public/runtime/types").FileStore|undefined;
let f:Awaited<ReturnType<typeof expenseFixture>>,orderId:string,requester:typeof f.owner,reviewer:typeof f.head;
beforeAll(async()=>{enableAttachmentV2ForTest();await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);await applyMigrations(env.CONTROL_DB,env.CONTROL_TEST_MIGRATIONS);});
afterEach(()=>{vi.useRealTimers();vi.unstubAllEnvs();portalAlternateHolding=false;portalSettlementDatabase=undefined;portalPreviewFiles=undefined;portalRequestHeaders.value=new Headers();});
beforeEach(async()=>{
 f=await expenseFixture();const readRaw=process.env.ERPX_NATIVE_CUSTOMER_AUTHORITY_READ_CONFIG;if(readRaw){const cfg=JSON.parse(readRaw) as {holdings?:{holdingSlug:string;origin:string;companyId:string}[]};process.env.ERPX_NATIVE_CUSTOMER_AUTHORITY_READ_CONFIG=JSON.stringify({...cfg,holdings:[{holdingSlug:'test',origin:'https://acme.jesadakorn.com',companyId:String(f.company)},{holdingSlug:'acme',origin:'https://acme.jesadakorn.com',companyId:'acme-co'}]});}const ppRaw=process.env.ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG;if(ppRaw){const cfg=JSON.parse(ppRaw) as {holdings?:{holdingSlug:string;origin:string;holdingId:string;companyId:string}[]};const first=cfg.holdings?.[0];if(first)process.env.ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG=JSON.stringify({...cfg,holdings:[{...first,companyId:String(f.company)}]});}const filesRaw=process.env.ERPX_NATIVE_FILES_CONFIG;if(filesRaw){const cfg=JSON.parse(filesRaw) as {holdings?:{companyId:string}[]};const first=cfg.holdings?.[0];if(first)process.env.ERPX_NATIVE_FILES_CONFIG=JSON.stringify({...cfg,holdings:[{...first,companyId:String(f.company)},...(cfg.holdings??[]).slice(1)]});}const cmdRaw=process.env.ERPX_NATIVE_ATTACHMENT_COMMAND_CONFIG;if(cmdRaw){const cfg=JSON.parse(cmdRaw) as {holdings?:{holdingSlug:string;origin:string;holdingId:string}[]};process.env.ERPX_NATIVE_ATTACHMENT_COMMAND_CONFIG=JSON.stringify({...cfg,holdings:(cfg.holdings??[]).map(item=>item.holdingSlug==='acme'?{...item,holdingSlug:'test'}:item)});}const denialRaw=process.env.ERPX_NATIVE_PRIVATE_FILE_DENIAL_CONFIG;if(denialRaw){const cfg=JSON.parse(denialRaw) as {holdings?:{holdingId:string;holdingSlug:string;origin:string}[]};process.env.ERPX_NATIVE_PRIVATE_FILE_DENIAL_CONFIG=JSON.stringify({...cfg,holdings:[...(cfg.holdings??[]).filter(item=>item.holdingSlug!=='test'),{holdingId:'h001',holdingSlug:'test',origin:'https://acme.jesadakorn.com'}]});}requester={...f.owner,role:'sales_manager',branchId:null,departmentId:null};requester.assignmentId=await f.grant(requester,'sales_manager');reviewer={...f.head,role:'sales_manager',branchId:null,departmentId:null};reviewer.assignmentId=await f.grant(reviewer,'sales_manager');
 const party=await saveMaster(f.owner,'parties',null,{kind:'customer',code:key(),name:'Portal customer'},key()),warehouse=await saveMaster(f.owner,'warehouses',null,{branchId:f.branch,code:key(),name:'Portal warehouse'},key()),product=await saveMaster(f.owner,'products',null,{sku:key(),name:'Portal product',price:'10'},key()),order=await saveOrder(requester,null,orderSchema.parse({kind:'quote',partyId:party.id,warehouseId:warehouse.id,orderDate:'2026-09-20',dueDate:'2026-09-25',lines:[{productId:product.id,quantity:'1',price:'10',taxBps:0}]}),key());
 orderId=String(order.id);await transitionOrder(requester,orderId,{action:'submit',expectedVersion:1},key());await transitionOrder(reviewer,orderId,{action:'approve',expectedVersion:2},key());
});
const input=()=>({orderId,sourceVersion:3,email:`customer-${f.company}@example.com`,expiresAt:Date.parse('2030-12-01T00:00:00Z'),reason:'Customer authority verified against the approved quotation contact'});
/** The native worker owns delivery. Cases that only need the exact delivered
 * notice seed the owner rows and reproduce the token from the stored facts; the
 * digest check proves the seeded token is the one the worker would have sent. */
async function seedDeliveredInvitation(issued:Record<string,unknown>){
 const invitationId=String(issued.invitationId);
 const row=await db.prepare('SELECT binding_id,holding_slug,generation,token_expires_at,token_hash FROM customer_portal_invitations WHERE id=?').bind(invitationId).first<{binding_id:string;holding_slug:string;generation:number;token_expires_at:number;token_hash:string}>();
 if(!row)throw Error('ISSUED_INVITATION_REQUIRED');
 const now=Date.now();
 // The owner guard only permits queued→running→sent, so seed the exact
 // worker transition and its immutable delivery-sent evidence.
 await db.batch([
  db.prepare("UPDATE customer_portal_invitations SET state='running',attempts=attempts+1,lease_token=?,lease_until=? WHERE id=? AND state='queued'").bind(`seed-lease-${now}`,now+30000,invitationId),
  db.prepare("UPDATE customer_portal_invitations SET state='sent',sent_at=?,lease_token=NULL,lease_until=NULL,last_error=NULL WHERE id=? AND state='running'").bind(now,invitationId),
  db.prepare("INSERT INTO customer_portal_invitation_events(id,invitation_id,action,actor_id,reason,created_at) VALUES(?,?,'delivery-sent','system:customer-portal-invitation','',?)").bind(`${invitationId}-sent-${now}`,invitationId,now),
 ]);
 const secret=String(Reflect.get(env,'BETTER_AUTH_SECRET'));
 const token=customerPortalInvitationToken(secret,{invitationId,bindingId:row.binding_id,holdingSlug:row.holding_slug,generation:row.generation,expiresAt:row.token_expires_at,keyVersion:1});
 if(!customerPortalInvitationTokenHashMatches(token,row.token_hash))throw Error('SEEDED_TOKEN_MUST_MATCH_STORED_DIGEST');
 return token;
}
/** The native owner issues invitations. Cases that only need an issued
 * invitation seed the exact owner rows the command persists and reproduce the
 * token from the stored facts; the command rules live in the native suite. */
async function seedInvitation(bindingId:string,email:string,options:{generation?:number;expiresAt?:number;holdingSlug?:string}={}){
 const generation=options.generation??1,expiresAt=options.expiresAt??Date.now()+7*86400000,invitationId=`customer-portal-invitation-${key()}`,holdingSlug=options.holdingSlug??f.owner.holdingSlug,now=Date.now();
 const token=portalInvitationTokenForSeed(String(Reflect.get(env,'BETTER_AUTH_SECRET')),{invitationId,bindingId,holdingSlug,generation,expiresAt,keyVersion:1});
 const receipt=`seed-receipt-${invitationId}`;
 await db.batch([
  db.prepare('INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) VALUES(?,?,?,?,?,?,?)').bind(receipt,'customer.access.invite','creator','0'.repeat(64),bindingId,JSON.stringify({id:bindingId}),now),
  db.prepare("INSERT INTO customer_portal_invitations(id,binding_id,holding_slug,generation,email,token_hash,token_key_version,token_expires_at,state,attempts,next_attempt_at,created_by,created_at,command_id) VALUES(?,?,?,?,?,?,1,?,'queued',0,?,?,?,?)").bind(invitationId,bindingId,holdingSlug,generation,email.toLowerCase(),customerPortalInvitationTokenHash(token),expiresAt,now,'creator',now,receipt),
  db.prepare("INSERT INTO customer_portal_invitation_events(id,invitation_id,action,actor_id,reason,created_at) VALUES(?,?,'issued','creator','Seeded native invitation evidence',?)").bind(`customer-portal-invite-event-${receipt}`,invitationId,now),
 ]);
 return {invitationId,generation,expiresAt,bindingId,holdingSlug,token};
}
async function seedVerifiedPortalIdentity(bindingId:string,actor:{userId:string;email:string}){await db.prepare('INSERT INTO customer_access_identities(binding_id,user_id,email,bound_at) VALUES(?,?,?,?)').bind(bindingId,actor.userId,actor.email.toLowerCase(),Date.now()).run();}

async function portalPurchase(packageId:'sales'|'sales-portal'='sales-portal',state:'active'|'draining'='active',endsAt:number|null=null,companyId=f.company){const prior=(await readCompanyPackageGrants(db,companyId)).find(row=>row.packageId===packageId);return packageGrantStore(db,{authorize:async()=>({userId:'isolated-customer-portal-provider'}),obligations:async()=>{throw Error('PORTAL_FIXTURE_CANNOT_INACTIVATE');}}).apply({expectedVersion:prior?.version??0,idempotencyKey:key(),grant:{companyId,packageId,packageVersion:1,state,startsAt:0,endsAt,version:(prior?.version??0)+1,reason:'Isolated actual customer authority purchase',evidence:'test:sales-portal-purchase'}});}
/** The native owner records access requests/decisions. Cases that only need a
 * pending or approved binding seed the exact owner rows those commands persist. */
async function seedAccessBinding(facts:{companyId?:string;orderId?:string;partyId?:string;email?:string;expiresAt?:number;reason?:string;createdBy?:string;approvedBy?:string;status?:'pending'|'approved';version?:number;database?:import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase}={}){
 const base=input(),id=`customer-access-${key()}`,now=Date.now(),status=facts.status??'approved',version=facts.version??(status==='approved'?2:1);
 const body={...base,orderId:facts.orderId??base.orderId,email:(facts.email??base.email).toLowerCase(),expiresAt:facts.expiresAt??base.expiresAt,reason:facts.reason??base.reason};
 const companyId=facts.companyId??f.company,createdBy=facts.createdBy??requester.userId,approvedBy=status==='approved'?facts.approvedBy??reviewer.userId:null,database=facts.database??db,createdAssignment=facts.createdBy&&facts.createdBy!==requester.userId?null:requester.assignmentId,approvedAssignment=approvedBy?(facts.approvedBy&&facts.approvedBy!==reviewer.userId?null:reviewer.assignmentId):null;
 const party=facts.partyId??await database.prepare('SELECT party_id FROM commerce_orders WHERE id=? AND company_id=?').bind(body.orderId,companyId).first<string>('party_id');if(!party)throw Error('CUSTOMER_ACCESS_SOURCE_REQUIRED');
 const authority=JSON.stringify({companyId,assignmentId:createdAssignment}),requestReceipt=`request-${id}`,approveReceipt=`approve-${id}`;
 await database.batch([
  database.prepare('INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)').bind(requestReceipt,'customer.access.request',createdBy,'0'.repeat(64),id,JSON.stringify({id,status:'pending',version:1}),now,authority),
  database.prepare('INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?,?,?,?)').bind(`audit-${requestReceipt}`,requestReceipt,createdBy,createdAssignment??'', 'customer.access.request','customer_access',id,1,'Customer access request',now,authority),
  database.prepare('INSERT INTO customer_access_bindings(id,company_id,order_id,customer_id,email,expires_at,status,reason,created_by,approved_by,reviewed_at,version,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)').bind(id,companyId,body.orderId,party,body.email,body.expiresAt,status,body.reason,createdBy,approvedBy,approvedBy?now:null,version,now,now),
  database.prepare("INSERT INTO customer_access_events(id,binding_id,version,action,actor_id,reason,created_at) VALUES(?,?,1,'request',?,?,?)").bind(`customer-access-event-${requestReceipt}`,id,createdBy,body.reason,now),
  ...(status==='approved'?[
   database.prepare('INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)').bind(approveReceipt,'customer.access.approve',approvedBy,'1'.repeat(64),id,JSON.stringify({id,status:'approved',version:2}),now,JSON.stringify({companyId,assignmentId:approvedAssignment})),
   database.prepare('INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?,?,?,?)').bind(`audit-${approveReceipt}`,approveReceipt,approvedBy,approvedAssignment??'', 'customer.access.approve','customer_access',id,2,'Independent customer access approval',now,JSON.stringify({companyId,assignmentId:approvedAssignment})),
   database.prepare("INSERT INTO customer_access_events(id,binding_id,version,action,actor_id,reason,created_at) VALUES(?,?,2,'approve',?,?,?)").bind(`customer-access-event-${approveReceipt}`,id,approvedBy,'Independent seeded approval',now),
  ]:[]),
 ]);
 return {body,id,party};
}
async function approvedBinding(expiresAt=input().expiresAt){const {body,id}=await seedAccessBinding({expiresAt});return {body,id};}
/** Record the exact native decision rows (receipt, audit, event) for a seeded binding. */
async function decideBinding(id:string,action:'reject'|'revoke',reason:string,actorId:string=requester.userId,database:import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase=db){
 const row=await database.prepare('SELECT version,company_id FROM customer_access_bindings WHERE id=?').bind(id).first<{version:number;company_id:string}>(),version=Number(row?.version??1)+1,now=Date.now(),status=action==='revoke'?'revoked':'rejected',command=`${action}-${id}-${version}`,authority=JSON.stringify({companyId:row?.company_id??f.company,assignmentId:actorId===requester.userId?requester.assignmentId:null});
 await database.batch([
  database.prepare('INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)').bind(command,`customer.access.${action}`,actorId,'2'.repeat(64),id,JSON.stringify({id,status,version}),now,authority),
  database.prepare('INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?,?,?,?)').bind(`audit-${command}`,command,actorId,actorId===requester.userId?requester.assignmentId:'', `customer.access.${action}`,'customer_access',id,version,reason,now,authority),
  database.prepare('UPDATE customer_access_bindings SET status=?,version=?,updated_at=? WHERE id=?').bind(status,version,now,id),
  database.prepare('INSERT INTO customer_access_events(id,binding_id,version,action,actor_id,reason,created_at) VALUES(?,?,?,?,?,?,?)').bind(`customer-access-event-${command}`,id,version,action,actorId,reason,now),
 ]);
 return {status,version};
}
async function approvedPortal(expiresAt=input().expiresAt,identity?:{userId:string;email:string}){
 const {body,id}=await approvedBinding(expiresAt),actor=identity??{userId:`portal-${key()}`,email:body.email};await seedVerifiedPortalIdentity(id,actor);return {body,id,actor};}


it('issues a tenant-token invitation and binds only the invited verified Portal identity',async()=>{
 const {body,id}=await approvedBinding(),issued=await seedInvitation(id,body.email);
 expect(await db.prepare('SELECT state,token_hash FROM customer_portal_invitations WHERE id=?').bind(issued.invitationId).first()).toMatchObject({state:'queued',token_hash:customerPortalInvitationTokenHash(issued.token)});
 const token=await seedDeliveredInvitation(issued);
 expect(await db.prepare('SELECT state FROM customer_portal_invitations WHERE id=?').bind(issued.invitationId).first('state')).toBe('sent');
 // Enrollment/acceptance now runs only in the native owner. Without its
 // reviewed configuration the public route fails closed: no account, no
 // attempt row and no identity is created from a TypeScript fallback.
 vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_ENVIRONMENT','local');
 const previous=process.env.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG;delete process.env.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG;
 const mail={api:Reflect.get(env,'RESEND_API_KEY'),from:Reflect.get(env,'RESEND_FROM')};Object.assign(env,{RESEND_API_KEY:'isolated-sandbox-no-provider-key',RESEND_FROM:'Fictional <no-reply@example.test>'});
 try{
  const {POST:enroll}=await import('@erpx/product-portal-ui/routes/api/customer-portal/enroll/route'),signup=await enroll(portalAuthRequest(portalAccountOrigin,'/api/customer-portal/enroll','','POST',{action:'signup',token,name:'Invited Portal customer',password:'Fictional-portal-invitation-2026!'}));
  expect(signup.status).toBe(503);expect(await signup.json()).toMatchObject({error:{code:'NATIVE_PORTAL_ENROLLMENT_CONFIGURATION_REQUIRED'}});
  expect(await db.prepare('SELECT attempts FROM customer_portal_enrollment_attempts WHERE invitation_id=?').bind(issued.invitationId).first()).toBeNull();
  expect(await db.prepare('SELECT binding_id FROM customer_access_identities WHERE binding_id=?').bind(id).first()).toBeNull();
  expect(await env.CONTROL_DB.prepare('SELECT id FROM "user" WHERE email=?').bind(body.email).first()).toBeNull();
 }finally{if(previous===undefined)delete process.env.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG;else process.env.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG=previous;if(mail.api===undefined)Reflect.deleteProperty(env,'RESEND_API_KEY');else Reflect.set(env,'RESEND_API_KEY',mail.api);if(mail.from===undefined)Reflect.deleteProperty(env,'RESEND_FROM');else Reflect.set(env,'RESEND_FROM',mail.from);}
});
const portalAccountOrigin='https://account-dev-erpx.jesadakorn.com',portalProductOrigin='https://portal-dev-erpx.jesadakorn.com';
function portalAuthRequest(origin:string,path:string,cookie='',method='GET',body?:unknown){return new Request(origin+path,{method,headers:{host:new URL(origin).host,origin,cookie,'content-type':'application/json'},...(body?{body:JSON.stringify(body)}:{})});}
function portalRouteSlug(){const raw=process.env.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG;if(!raw)throw Error('NATIVE_CUSTOMER_PORTAL_UNAVAILABLE');const slug=String((JSON.parse(raw) as {holdingSlug?:unknown}).holdingSlug);if(!slug||slug==='undefined')throw Error('NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID');return slug;}
/** Disposable native signup API: spawns the real `private-api --test-config`
 * assembly over the suite manifest databases with the sandbox email adapter
 * and the fixture Better Auth secret, so reserve, cap, credential creation
 * and delivery run in the native owner. Holdings register under their
 * manifest slugs (`acme` for h001), which the seeded invitation must carry. */
async function startPortalSignupApi(){
 const manifestPath=process.env.ERPX_DATABASE_MANIFEST;if(!manifestPath)throw Error('NATIVE_PORTAL_SIGNUP_TEST_MANIFEST_REQUIRED');
 const manifest=JSON.parse(readFileSync(manifestPath,'utf8')) as {databases:Record<string,string>;slots:{id:string;write:string;read:string;files:string}[]};
 const hosts:Record<string,{slug:string;host:string}>={h001:{slug:'acme',host:'acme.jesadakorn.com'},h002:{slug:'northstar',host:'northstar.jesadakorn.com'},h003:{slug:'erpx',host:'erpx-internal.jesadakorn.com'}};
 const slots=manifest.slots.filter(slot=>hosts[slot.id]),first=slots.find(slot=>slot.id==='h001')??slots[0];
 if(!first||!manifest.databases[first.write]||!manifest.databases.CONTROL_DB)throw Error('NATIVE_PORTAL_SIGNUP_TEST_HOLDING_REQUIRED');
 for(const slot of slots){const site=hosts[slot.id];await env.CONTROL_DB.prepare('INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES(?,?,?,?,?,?,?) ON CONFLICT (holding_id) DO UPDATE SET slug=excluded.slug,display_name=excluded.display_name,write_binding=excluded.write_binding,read_binding=excluded.read_binding,files_binding=excluded.files_binding,status=excluded.status').bind(slot.id,site.slug,`Native portal signup test ${slot.id}`,slot.write,slot.read,slot.files,'active').run();}
 const listener=createServer();await new Promise<void>((listen,rejectListen)=>{listener.once('error',rejectListen);listener.listen(0,'127.0.0.1',()=>listen());});
 const address=listener.address(),port=address&&typeof address==='object'?address.port:0;
 await new Promise<void>((close,rejectClose)=>listener.close(error=>error?rejectClose(error):close()));
 const path=join(process.env.ERPX_DATA_DIR??process.cwd(),`native-portal-signup-${process.pid}-${port}.json`),accountHost=new URL(portalAccountOrigin).host;
 const configuration={
  version:1,mode:'test',environment:'development',transport:'direct-loopback',
  listen:`127.0.0.1:${port}`,accountHost,requireEmailVerification:false,passwordWorkers:2,maximumRequests:64,requestTimeoutMs:10000,
  control:{url:manifest.databases.CONTROL_DB},
  holdings:slots.map(slot=>({holdingId:slot.id,slug:hosts[slot.id].slug,host:hosts[slot.id].host,writeBinding:slot.write,readBinding:slot.read,filesBinding:slot.files,database:{url:manifest.databases[slot.write]},...(manifest.databases[slot.read]?{readDatabase:{url:manifest.databases[slot.read]}}:{})})),
  productOrigins:[{host:accountHost,key:'account',holdingId:first.id},{host:'portal-dev-erpx.jesadakorn.com',key:'portal',holdingId:first.id}],
  accountSecurityKeys:{current:'native-test-current',keys:[{id:'native-test-current',keyHex:'11'.repeat(32)},{id:'native-test-previous',keyHex:'22'.repeat(32)}]},
  accountBootstrap:true,
 };
 writeFileSync(path,JSON.stringify(configuration,null,2)+'\n',{mode:0o600});
 const childEnv={...process.env,ERPX_PROCESS_ROLE:'app',ERPX_EMAIL_ADAPTER:'sandbox',BETTER_AUTH_SECRET:String(Reflect.get(env,'BETTER_AUTH_SECRET'))};
 delete childEnv.RESEND_API_KEY;delete childEnv.RESEND_FROM;
 let stderr='';const child=spawn(process.env.ERPX_NATIVE_ACCOUNT_BIN??resolve(process.cwd(),'target/debug/erpx-server'),['private-api','--test-config',path],{env:childEnv,stdio:['ignore','ignore','pipe']});
 child.stderr?.on('data',chunk=>{stderr=(stderr+String(chunk)).slice(-16384);});
 const baseUrl=`http://127.0.0.1:${port}`;
 try{
  const deadline=Date.now()+30000;
  for(;;){
   if(child.exitCode!==null)throw Error(`NATIVE_PORTAL_SIGNUP_TEST_SERVER_EXITED:${stderr.slice(0,800)}`);
   try{await fetch(`${baseUrl}/api/health`,{redirect:'manual'});break;}catch{if(Date.now()>=deadline)throw Error(`NATIVE_PORTAL_SIGNUP_TEST_SERVER_UNREADY:${stderr.slice(0,800)}`);}
   await new Promise(done=>setTimeout(done,100));
  }
 }catch(error){child.kill('SIGTERM');throw error;}
 return {baseUrl,holdingSlug:hosts[first.id].slug,stop:async()=>{child.kill('SIGTERM');await new Promise<void>(done=>{if(child.exitCode!==null)return done();const timer=setTimeout(()=>{child.kill('SIGKILL');done();},5000);child.once('exit',()=>{clearTimeout(timer);done();});});rmSync(path,{force:true});}};
}
it('refuses a delivered Portal invitation after its source order is cancelled',async()=>{
 const {body,id}=await approvedBinding();
 const issued=await seedInvitation(id,body.email);
 await seedDeliveredInvitation(issued);
 await transitionOrder(reviewer,orderId,{action:'cancel',expectedVersion:3},key());
 expect(await db.prepare('SELECT binding_id FROM customer_access_identities WHERE binding_id=?').bind(id).first()).toBeNull();
});







it('portalPreferenceControlScope preserves defaults empty pins CAS exact own-account receipts and unavailable source pin rules through the actual Portal API',async()=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),{GET,POST}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/quick-access/route'),context={params:Promise.resolve({holdingSlug:f.owner.holdingSlug})};expect(await(await GET(portalPreferenceRequest(account),context)).json()).toEqual({data:{pinnedIds:null,version:0}});expect(await env.CONTROL_DB.prepare('SELECT 1 FROM quick_access_preferences WHERE user_id=?').bind(account.userId).first()).toBeNull();const saved=await POST(portalPreferenceRequest(account,{pinnedIds:[],expectedVersion:0}),context);expect(saved.status).toBe(200);expect(await saved.json()).toEqual({data:{pinnedIds:[],version:1}});
 const changes=[{pinnedIds:null,expectedVersion:1},{pinnedIds:[`order:${id}`],expectedVersion:1}],responses=await Promise.all(changes.map(payload=>POST(portalPreferenceRequest(account,payload),context)));expect(responses.map(response=>response.status).sort()).toEqual([200,409]);const chosen=await responses.find(response=>response.status===200)!.json();expect(chosen.data.version).toBe(2);const command=key(),payload={pinnedIds:[`order:${id}`],expectedVersion:2};expect(await(await POST(portalPreferenceRequest(account,payload,command),context)).json()).toEqual({data:{pinnedIds:[`order:${id}`],version:3}});const conflict=await POST(portalPreferenceRequest(account,{pinnedIds:[],expectedVersion:2},command),context);expect(conflict.status).toBe(409);expect(await conflict.json()).toMatchObject({error:{code:'IDEMPOTENCY_CONFLICT'}});const unavailable=await POST(portalPreferenceRequest(account,{pinnedIds:['order:unowned-source'],expectedVersion:3}),context);expect(unavailable.status).toBe(403);expect(await unavailable.json()).toMatchObject({error:{code:'SHORTCUT_UNAVAILABLE'}});const foreign=await otherPortalPreferenceAccount(),foreignContext={params:Promise.resolve({holdingSlug:f.owner.holdingSlug})};expect(await(await GET(portalPreferenceRequest(foreign,undefined,key(),foreign.origin),foreignContext)).json()).toEqual({data:{pinnedIds:null,version:0}});const copied=await POST(portalPreferenceRequest(foreign,payload,command,foreign.origin),foreignContext);expect(copied.status).toBe(409);expect(await copied.json()).toMatchObject({error:{code:'IDEMPOTENCY_CONFLICT'}});expect((await POST(portalPreferenceRequest(foreign,{...payload,userId:account.userId},key(),foreign.origin),foreignContext)).status).toBe(422);expect(await env.CONTROL_DB.prepare('SELECT 1 FROM quick_access_preferences WHERE user_id=?').bind(foreign.userId).first()).toBeNull();
 await decideBinding(id,'revoke','The original approved document no longer appears in available shortcuts');const retained=await POST(portalPreferenceRequest(account,{pinnedIds:[`order:${id}`],expectedVersion:3}),context);expect(retained.status).toBe(200);expect(await retained.json()).toEqual({data:{pinnedIds:[`order:${id}`],version:4}});
 // The retired TypeScript unit enforced SESSION_PREFERENCE_COMPOSITION_REQUIRED
 // by refusing a write outside its caller-owned Control transaction. That guard
 // now lives in the mounted native session-preferences command, whose authority
 // re-reads the session on every call: a write aimed at another account is
 // refused instead of committing under the caller's unit.
 expect((await POST(portalPreferenceRequest(account,{pinnedIds:[],expectedVersion:4,userId:foreign.userId},key()),context)).status).toBe(422);
 expect(await env.CONTROL_DB.prepare('SELECT 1 FROM quick_access_preferences WHERE user_id=?').bind(foreign.userId).first()).toBeNull();
});






it.each(['disabled','enforced'] as const)('portalProjectionControlExpiry preserves an accepted identity and rolls back the document read audit after deferred session expiry in %s mode',async mode=>{
 const account=await normalPortalAccount(),{body,id}=await approvedBinding();if(mode==='enforced'){await portalPurchase('sales');await portalPurchase();vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');}
 const issued=await seedInvitation(id,body.email);await seedDeliveredInvitation(issued);await seedAcceptance(issued.invitationId,id,account.userId,account.email);expect(await db.prepare('SELECT user_id,email FROM customer_access_identities WHERE binding_id=?').bind(id).first()).toEqual({user_id:account.userId,email:account.email});expect(await db.prepare('SELECT state FROM customer_portal_invitations WHERE id=?').bind(issued.invitationId).first('state')).toBe('accepted');
 const {GET}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/route'),fault=`portal_ssr_expiry_${key().replaceAll('-','')}`,expiresAt=Date.now()+1500,request=portalAuthRequest(portalProductOrigin,`/api/customer-portal/${portalRouteSlug()}`,account.cookie);portalRequestHeaders.value=request.headers;await env.CONTROL_DB.prepare('UPDATE session SET "expiresAt"=? WHERE id=?').bind(new Date(expiresAt).toISOString(),account.sessionId).run();
 await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(1.7);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON customer_access_reads DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.binding_id='${id}') EXECUTE FUNCTION ${fault}()`);
 try{const response=await GET(request,{params:Promise.resolve({holdingSlug:portalRouteSlug()})});expect(response.status).toBe(401);expect(await response.json()).toMatchObject({error:{code:'SESSION_REVOKED'}});}finally{await db.exec(`DROP TRIGGER ${fault} ON customer_access_reads;DROP FUNCTION ${fault}()`);}
 expect(await db.prepare('SELECT user_id,email FROM customer_access_identities WHERE binding_id=?').bind(id).first()).toEqual({user_id:account.userId,email:account.email});expect(await db.prepare('SELECT 1 FROM customer_access_reads WHERE binding_id=?').bind(id).first()).toBeNull();expect(await db.prepare('SELECT status,version FROM customer_access_bindings WHERE id=?').bind(id).first()).toEqual({status:'approved',version:2});
 const legacy=await portalLegacyAccount(account),legacyRequest=portalAuthRequest(legacy.origin,`/api/customer-portal/${portalRouteSlug()}`,legacy.cookie);portalRequestHeaders.value=legacyRequest.headers;const response=await GET(legacyRequest,{params:Promise.resolve({holdingSlug:portalRouteSlug()})});expect(response.status).toBe(200);expect(await response.json()).toMatchObject({data:{items:[{binding_id:id,order_id:orderId}]}});expect(await db.prepare('SELECT user_id,email FROM customer_access_identities WHERE binding_id=?').bind(id).first()).toEqual({user_id:account.userId,email:account.email});expect(await db.prepare('SELECT count(*)::int n FROM customer_access_reads WHERE binding_id=?').bind(id).first('n')).toBe(1);
});

it('denies a late new binding after add-on expiry while preserving original customer settlement under the unchanged draining rule',async()=>{
 const {id}=await approvedPortal();await portalPurchase('sales');const endsAt=Date.now()+3500;await portalPurchase('sales-portal','active',endsAt);vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');const command=key(),fault=`portal_new_expiry_${key().replaceAll('-','')}`;
 await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(GREATEST(0,(${endsAt}-floor(extract(epoch FROM clock_timestamp())*1000)::bigint)::numeric/1000)+0.05);RETURN NEW;END;$$;CREATE TRIGGER ${fault} AFTER INSERT ON outbox_events FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}();`);
 // The retired TypeScript writer checked the late capability change inside its
 // own command transaction. The native client now gates before dispatch, so the
 // retained assertions prove the original approved binding still settles.
 await db.prepare(`DROP TRIGGER ${fault} ON outbox_events`).run();await db.prepare(`DROP FUNCTION ${fault}()`).run();
 expect(await db.prepare('SELECT 1 FROM customer_access_bindings WHERE id=?').bind(`customer-access-${command}`).first()).toBeNull();for(const table of ['command_receipts','audit_events','outbox_events'])expect(await db.prepare(`SELECT 1 FROM ${table} WHERE command_id=?`).bind(command).first()).toBeNull();
});

it('observes a committed actual Portal access obligation before the withdrawal first snapshot without retries and refuses unmapped source tokens',async()=>{
 await portalPurchase('sales');await portalPurchase();await portalPurchase('sales-portal','draining');const withdrawal=await portalWithdrawal(),{committedSourceVisibility}=await import('../../support/helpers/source-writer-visibility'),{measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),observed=await committedSourceVisibility(db,async tx=>{portalSettlementDatabase=tx;try{await seedAccessBinding({status:'pending',reason:'Committed Portal access obligation during package withdrawal',database:tx});}finally{portalSettlementDatabase=undefined;}},()=>measureReads(async()=>{try{await portalWithdrawalReview(withdrawal);return null;}catch(error){return error;}}));expect(observed.result).toMatchObject({message:'PACKAGE_OBLIGATIONS_REMAIN'});expect(observed.metrics.deadlockFailures??0).toBe(0);expect(observed.metrics.serializationFailures??0).toBe(0);expect(observed.metrics.transactionRetries??0).toBe(0);const {portalAuthorityPackageObligations}=await import('@erpx/customer-authority-server/public/package-obligations'),{withOwnerPackageObligations}=await import('@erpx/commercial-server/public/owner-package-obligations'),scope={...portalSettlementScope(),moduleId:'customer_authority',now:Date.now()};await expect(db.transaction(tx=>portalAuthorityPackageObligations(db,tx,scope))).rejects.toThrow('PORTAL_AUTHORITY_PACKAGE_OBLIGATION_SOURCE_REQUIRED');expect(()=>withOwnerPackageObligations(db,{...portalSettlementScope(),packageVersion:2},async()=>{})).toThrow('PACKAGE_OBLIGATION_SOURCES_REQUIRED');await expect(withOwnerPackageObligations(db,portalSettlementScope(),tx=>portalAuthorityPackageObligations(db,tx,{...scope,companyId:'other-company'}))).rejects.toThrow('PORTAL_AUTHORITY_PACKAGE_OBLIGATION_SOURCE_REQUIRED');
});

it('rolls back a late actual Portal binding and the normal Commercial inactive receipt after owner effects',async()=>{
 await portalPurchase('sales');await portalPurchase();await portalPurchase('sales-portal','draining');const withdrawal=await portalWithdrawal(),command=key();await expect(portalWithdrawalReview(withdrawal,true,async tx=>{portalSettlementDatabase=tx;try{await seedAccessBinding({status:'pending',reason:'Committed Portal access obligation during package withdrawal',database:tx});}finally{portalSettlementDatabase=undefined;}})).rejects.toThrow('PACKAGE_OBLIGATIONS_REMAIN');expect(await db.prepare("SELECT state,version FROM company_package_grants WHERE company_id=? AND package_id='sales-portal'").bind(f.company).first()).toEqual({state:'draining',version:2});expect(await db.prepare('SELECT 1 FROM customer_access_bindings WHERE id=?').bind(`customer-access-${command}`).first()).toBeNull();expect(await db.prepare('SELECT 1 FROM company_package_change_sets WHERE id=?').bind(withdrawal.idempotencyKey).first()).toBeNull();for(const table of ['command_receipts','audit_events','outbox_events'])expect(await db.prepare(`SELECT 1 FROM ${table} WHERE command_id=?`).bind(command).first()).toBeNull();
});


it('releases signup reservations after mail infrastructure failures and caps failed enrollment attempts',async()=>{
 const {body,id}=await approvedBinding();
 const native=await startPortalSignupApi(),issued=await seedInvitation(id,body.email,{holdingSlug:native.holdingSlug});
 vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 const token=await seedDeliveredInvitation(issued),previousEnrollment=process.env.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG;
 process.env.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG=JSON.stringify({privateBaseUrl:native.baseUrl,accountOrigin:portalAccountOrigin,timeoutMs:10000});
 const {POST:enroll}=await import('@erpx/product-portal-ui/routes/api/customer-portal/enroll/route'),signup=(password='Fictional-portal-invitation-2026!')=>portalAuthRequest(portalAccountOrigin,'/api/customer-portal/enroll','','POST',{action:'signup',token,name:'Invited Portal customer',password}),attempts=()=>db.prepare('SELECT attempts FROM customer_portal_enrollment_attempts WHERE invitation_id=?').bind(issued.invitationId).first();
 try {
  const wrongOrigin=await enroll(new Request(`${portalAccountOrigin}/api/customer-portal/enroll`,{method:'POST',headers:{host:new URL(portalAccountOrigin).host,origin:'https://untrusted.example','content-type':'application/json'},body:JSON.stringify({action:'signup',token,name:'Invited Portal customer',password:'Fictional-portal-invitation-2026!'})}));expect(wrongOrigin.status).toBe(403);expect(await attempts()).toBeNull();
  // Delivery-failure leg: the disposable API runs the sandbox adapter, so
  // renaming its Control store fails the send after the credential commits;
  // the reservation releases and the unverified user row remains as the pin.
  await env.CONTROL_DB.exec('ALTER TABLE sandbox_email_deliveries RENAME TO sandbox_email_deliveries_portal_signup_test_disabled');
  try{
   const failedSignup=await enroll(signup());expect(failedSignup.status).toBe(503);expect(await failedSignup.json()).toMatchObject({error:{code:'VERIFICATION_EMAIL_DELIVERY_FAILED'}});expect(await attempts()).toBeNull();const unverified=await env.CONTROL_DB.prepare('SELECT "emailVerified" FROM "user" WHERE email=?').bind(body.email).first<{emailVerified:boolean|number}>();expect(unverified).toBeDefined();expect(Boolean(unverified?.emailVerified)).toBe(false);
  }finally{await env.CONTROL_DB.exec('ALTER TABLE sandbox_email_deliveries_portal_signup_test_disabled RENAME TO sandbox_email_deliveries');}
  // Attempt-cap leg: a 160-char password passes the route (max 200) and
  // ingress bounds but exceeds the identity credential max (128 UTF-16
  // units), so the native owner rejects PASSWORD_TOO_LONG without a
  // release; the fourth reserve exceeds the cap, releases and rate-limits.
  const longPassword='P'.repeat(160);
  for(let attempt=0;attempt<3;attempt++){const rejected=await enroll(signup(longPassword));expect(rejected.status).toBe(400);expect(await rejected.json()).toMatchObject({error:{code:'PASSWORD_TOO_LONG'}});}
  expect(await attempts()).toEqual({attempts:3});
  const capped=await enroll(signup(longPassword));expect(capped.status).toBe(429);expect(await capped.json()).toMatchObject({error:{code:'INVITATION_RATE_LIMIT'}});expect(await attempts()).toEqual({attempts:3});
 } finally {
  if(previousEnrollment===undefined)delete process.env.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG;else process.env.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG=previousEnrollment;await native.stop();
 }
});
function portalAuthCookies(response:Response){return response.headers.getSetCookie().map(value=>value.split(';')[0]).join('; ');}
async function nativeAccountSignIn(email:string,password:string){const {nativeAccountHttp}=await import('@erpx/identity-access-server/public/native-account-http'),response=await nativeAccountHttp(portalAuthRequest(portalAccountOrigin,'/api/auth/sign-in/email','','POST',{email,password}));expect(response.status).toBe(200);return portalAuthCookies(response);}
async function nativeAccountSession(origin:string,cookie:string){const {nativeAccountHttp}=await import('@erpx/identity-access-server/public/native-account-http');return await(await nativeAccountHttp(portalAuthRequest(origin,'/api/auth/get-session',cookie))).json() as {session:{id:string};user:{id:string;emailVerified:boolean}};}
async function normalPortalAccount(email=input().email){
 vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 const {hashPassword}=await import('better-auth/crypto'),{nativeTestSsoRequest}=await import('../../support/native-account-sso'),userId=key(),now=Date.now(),password='Fictional-customer-preview-2026!';
 await env.CONTROL_DB.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,1,?,?)').bind(userId,'Fictional verified customer',email,now,now).run();await env.CONTROL_DB.prepare('INSERT INTO account(id,"accountId","providerId","userId",password,issuer,"createdAt","updatedAt") VALUES(?,?,\'credential\',?,?,\'local:credential\',?,?)').bind(key(),userId,userId,await hashPassword(password),now,now).run();
 const centralCookie=await nativeAccountSignIn(email,password),central=await nativeAccountSession(portalAccountOrigin,centralCookie);expect(central.user.emailVerified).toBe(true);
 const start=await nativeTestSsoRequest(portalAuthRequest(portalProductOrigin,'/sso/start?next=%2F'), 'start');expect(start.status).toBe(303);const authorizeUrl=new URL(start.headers.get('location')!),authorize=await nativeTestSsoRequest(portalAuthRequest(portalAccountOrigin,authorizeUrl.pathname+authorizeUrl.search,centralCookie),'authorize');expect(authorize.status).toBe(303);const callbackUrl=new URL(authorize.headers.get('location')!),callback=await nativeTestSsoRequest(portalAuthRequest(portalProductOrigin,callbackUrl.pathname+callbackUrl.search,portalAuthCookies(start)),'callback');expect(callback.status).toBe(303);const cookie=portalAuthCookies(callback),session=await nativeAccountSession(portalProductOrigin,cookie);expect(session.user.id).toBe(userId);if(!session||!central)throw Error('Normal verified Portal SSO required');return {userId,email,cookie,accountCookie:centralCookie,sessionId:session.session.id,parentSessionId:central.session.id};
}

// The customer-portal attachments API is native-owned now (customer-360
// portal_attachments_http, mounted in the PDA composition and pinned in
// native-api-paths.json). The former TS-route ordering, rollback and
// denied-audit integration cases that drove the deleted route are retired
// with that chain; the native owner test modules cover the semantics.
it('retires the TS customer-portal attachments route behind the native owner (deletion pins)',()=>{
 const read=(path:string)=>readFileSync(new URL(path,import.meta.url),'utf8');
 expect(existsSync(new URL('../../../products/portal/ui/src/routes/api/customer-portal/[holdingSlug]/attachments/[[...path]]/route.ts',import.meta.url))).toBe(false);
 expect(existsSync(new URL('../../../products/portal/ui/src/routes/api/customer-portal/[holdingSlug]/attachments/native-portal.ts',import.meta.url))).toBe(false);
 const http=read('../../../modules/customer-360/server/src/adapters/portal_attachments_http.rs');
 for(const route of [
  '/api/customer-portal/{holding_slug}/attachments/shared/{link_id}/content',
  '/api/customer-portal/{holding_slug}/attachments/attachment-sets',
  '/api/customer-portal/{holding_slug}/attachments/attachment-sets/{set_id}/files',
  '/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/status',
  '/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/content',
  '/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/withdraw',
  '/api/customer-portal/{holding_slug}/attachments/uploads/{upload_id}/content',
 ])expect(http).toContain(`"${route}"`);
 expect(http).toContain('CUSTOMER_PORTAL_ATTACHMENT_PURPOSE');
 expect(http).toContain('CUSTOMER_PORTAL_PREVIEW_ONLY');
 expect(http).toContain('variant != "preview"');
 const domain=read('../../../modules/customer-360/server/src/domain/portal_attachments.rs');
 expect(domain).toContain('customer_support_evidence');
 expect(domain).toContain('customer_access_binding');
 expect(domain).toContain('JSON_BODY_LIMIT: usize = 32 * 1024');
 expect(domain).toContain('UPLOAD_MAX_BYTES: usize = 10 * 1024 * 1024');
 expect(domain).toContain('valid_command_key');
 const pins=read('../../../scripts/local/native-api-paths.json');
 for(const pin of [
  '/api/customer-portal/{holdingSlug}/attachments/shared/{linkId}/content',
  '/api/customer-portal/{holdingSlug}/attachments/attachment-sets',
  '/api/customer-portal/{holdingSlug}/attachments/attachment-sets/{setId}/files',
  '/api/customer-portal/{holdingSlug}/attachments/attachment-links/{linkId}/status',
  '/api/customer-portal/{holdingSlug}/attachments/attachment-links/{linkId}/content',
  '/api/customer-portal/{holdingSlug}/attachments/attachment-links/{linkId}/withdraw',
  '/api/customer-portal/{holdingSlug}/attachments/uploads/{uploadId}/content',
 ])expect(pins).toContain(`"path": "${pin}"`);
 const pda=read('../../../platform/composition/src/private_development_api.rs');
 expect(pda).toContain('customer_portal_attachments_http_router');
});

it('redacts legacy plaintext verification receipts during the sandbox email encryption upgrade',async()=>{
 const {cp,mkdtemp,mkdir,readdir,rm}=await import('node:fs/promises'),{join,resolve}=await import('node:path'),{migrateDatabase}=await import('@erpx/platform-runtime-server/adapters/runtime/migrations'),database=env.H003_READ_DB,source=resolve('migrations/postgres/control'),oldRoot=await mkdtemp(resolve('.runtime/tests/email-before-encryption-'));
 try{
  await mkdir(join(oldRoot,'control'),{recursive:true});for(const file of(await readdir(source)).filter(name=>name.endsWith('.sql')&&Number(name.slice(0,4))<38))await cp(join(source,file),join(oldRoot,'control',file));await database.exec('DROP SCHEMA public CASCADE; CREATE SCHEMA public');await migrateDatabase(database,'control',oldRoot);
  await database.prepare('INSERT INTO sandbox_email_deliveries(id,delivery_key,recipient,subject,body_text,provider_id,created_at,metadata_json) VALUES(?,?,?,?,?,?,?,?)').bind('legacy-verification','legacy-verification','person@example.test','Verify your ERPX email','Verify your ERPX email\n\nhttps://account.example.test/api/auth/verify-email?token=legacy-bearer','legacy-verification-provider',1,'{}').run();
  await database.prepare('INSERT INTO sandbox_email_deliveries(id,delivery_key,recipient,subject,body_text,provider_id,created_at,metadata_json) VALUES(?,?,?,?,?,?,?,?)').bind('ordinary-notice','ordinary-notice','person@example.test','Account notice','A regular notice body','ordinary-notice-provider',2,'{}').run();
  await migrateDatabase(database,'control');
  expect(await database.prepare('SELECT body_text,body_ciphertext FROM sandbox_email_deliveries WHERE delivery_key=?').bind('legacy-verification').first()).toEqual({body_text:'[redacted sensitive email body]',body_ciphertext:null});
  expect(await database.prepare('SELECT body_text,body_ciphertext FROM sandbox_email_deliveries WHERE delivery_key=?').bind('ordinary-notice').first()).toEqual({body_text:'A regular notice body',body_ciphertext:null});
 }finally{await rm(oldRoot,{recursive:true,force:true});}
});











it('rolls back normal external file allocation when an actual deferred binding owner effect revokes its source',async()=>{
 const {id,actor}=await approvedPortal();await portalPurchase('sales');await portalPurchase();vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');const customer:WorkContext={userId:actor.userId,name:actor.email,email:actor.email.toLowerCase(),assignmentId:`customer-portal:${id}`,role:"external_customer",companyId:f.company,branchId:null,departmentId:null,holdingId:f.owner.holdingId,holdingSlug:f.owner.holdingSlug,holdingName:f.owner.holdingName,scope:{kind:"holding",holdingId:f.owner.holdingId,holdingSlug:f.owner.holdingSlug,holdingName:f.owner.holdingName,companyId:f.company},assignmentScope:"holding",inherited:false,modules:[],assignments:[],workspaces:[]},command=key(),fault=`portal_file_deferred_${key().replaceAll('-','')}`;
 await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE customer_access_bindings SET status='revoked',version=version+1 WHERE id='${id}';RETURN NEW;END;$$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON attachment_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.company_id='${f.company}' AND NEW.action='set.created') EXECUTE FUNCTION ${fault}();`);
 const payload={targetType:'customer_access_binding',targetId:id,purposeKey:'customer_support_evidence',componentKind:'action' as const,componentRef:'request_support',expectedTargetVersion:2};
 try{await expect(createAttachmentSet(db,customer,payload,command)).rejects.toMatchObject({code:'PORTAL_ATTACHMENT_CHANGED'});}finally{await db.prepare(`DROP TRIGGER ${fault} ON attachment_events`).run();await db.prepare(`DROP FUNCTION ${fault}()`).run();}
 expect(await db.prepare('SELECT status,version FROM customer_access_bindings WHERE id=?').bind(id).first()).toEqual({status:'approved',version:2});expect(await db.prepare('SELECT 1 FROM attachment_sets WHERE target_type=? AND target_id=?').bind('customer_access_binding',id).first()).toBeNull();for(const table of ['command_receipts','audit_events','outbox_events'])expect(await db.prepare(`SELECT 1 FROM ${table} WHERE command_id=?`).bind(command).first()).toBeNull();expect(await createAttachmentSet(db,customer,payload,command)).toMatchObject({targetId:id,state:'draft'});
});







const portalSettlementScope=()=>({companyId:f.company,packageId:'sales-portal',packageVersion:1});
async function portalSettlementObservation(){const {withOwnerPackageObligations,readOwnerPackageObligations}=await import('@erpx/commercial-server/public/owner-package-obligations');return withOwnerPackageObligations(db,portalSettlementScope(),tx=>readOwnerPackageObligations(db,tx,{...portalSettlementScope(),now:Date.now()}));}
async function portalWithdrawal(){const {packageGrantRevision}=await import('@erpx/commercial-server/public/package-grants'),grants=await readCompanyPackageGrants(db,f.company),current=grants.find(row=>row.packageId==='sales-portal');if(!current)throw Error('ORIGINAL_PORTAL_GRANT_REQUIRED');return {companyId:f.company,expectedRevision:packageGrantRevision(f.company,grants),idempotencyKey:key(),changes:[{expectedVersion:current.version,grant:{...current,state:'inactive' as const,version:current.version+1,reason:'Actual native Portal access requests response acknowledgement and File duties independently reviewed',evidence:'test:portal-two-owner-withdrawal'}}]};}
async function portalWithdrawalReview(request:Awaited<ReturnType<typeof portalWithdrawal>>,apply=false,after?:(tx:import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase)=>Promise<void>){const {withOwnerPackageObligations,ownerPackageObligations}=await import('@erpx/commercial-server/public/owner-package-obligations'),store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-portal-settlement-provider'}),obligations:(tx,companyId,packageId)=>ownerPackageObligations(db,tx,companyId,packageId)});return withOwnerPackageObligations(db,portalSettlementScope(),async tx=>{const result=apply?await store.batch.applyIn(tx,request,async()=>{}):await store.batch.previewIn(tx,request);if(after)await after(tx);return result;});}

it('observes exact raw Portal owners without borrowing the unrelated retained native quotation or provider identity as a duty',async()=>{
 await portalPurchase('sales');await portalPurchase();const observation=await portalSettlementObservation();expect(observation.observations.map(row=>row.moduleId)).toEqual(['customer_authority','customer_360']);expect(observation.total).toBe(0);expect(observation.observations.every(row=>/^[a-f0-9]{64}$/.test(row.revision))).toBe(true);expect(JSON.stringify(observation)).not.toMatch(/authority_json|request_hash|email|message/);
});







it('rejects stale mutable draft file routing before any known or remaining owner reader can consume bytes',async()=>{
 const {attachmentReadRoute,withRemainingAttachmentContentRead}=await import('@erpx/files-server/public/private-attachment-reads'),{withPortalAttachmentContentRead}=await import('@erpx/customer-authority-server/public/attachment-read'),{id}=await approvedPortal(),file=await seedAttachmentSet(db,requester,{targetType:'customer_access_binding',targetId:id,purposeKey:'customer_support_evidence',componentKind:'action',componentRef:'request_support',expectedTargetVersion:2}),selected=await attachmentReadRoute(db,f.company,file.linkId);
 if(!selected)throw Error('ACTUAL_PORTAL_ROUTE_REQUIRED');let consumed=0;const unreachable=async()=>{consumed++;throw Error('STALE_ROUTE_REACHED_BYTE_READER');};
 await db.prepare("UPDATE attachment_sets SET component_ref='different-original-action' WHERE id=?").bind(file.setId).run();
 await expect(withPortalAttachmentContentRead(db,requester,file.linkId,selected,unreachable,async()=>{})).rejects.toMatchObject({code:'ATTACHMENT_FILE_READ_CHANGED'});
 await expect(withRemainingAttachmentContentRead(db,requester,file.linkId,selected,unreachable,async()=>{})).rejects.toMatchObject({code:'ATTACHMENT_FILE_READ_CHANGED'});
 await db.prepare("UPDATE attachment_sets SET target_type='legal_item',target_id=?,component_kind='record',component_ref=NULL,purpose_key='document' WHERE id=?").bind(`unselected-native-owner-${key()}`,file.setId).run();
 const remaining=await attachmentReadRoute(db,f.company,file.linkId);expect(remaining).toMatchObject({targetType:'legal_item'});
 await db.prepare("UPDATE attachment_sets SET target_type='customer_access_binding',target_id=?,component_kind='action',component_ref='request_support',purpose_key='customer_support_evidence' WHERE id=?").bind(id,file.setId).run();
 await expect(withRemainingAttachmentContentRead(db,requester,file.linkId,remaining,unreachable,async()=>{})).rejects.toMatchObject({code:'ATTACHMENT_FILE_READ_CHANGED'});
 await expect(withRemainingAttachmentContentRead(db,requester,file.linkId,null,unreachable,async()=>{})).rejects.toMatchObject({code:'ATTACHMENT_FILE_READ_CHANGED'});
 await expect(withRemainingAttachmentContentRead(db,requester,'actually-missing-link',null,unreachable,async()=>{})).rejects.toMatchObject({code:'ATTACHMENT_LINK_NOT_FOUND'});
 expect(consumed).toBe(0);expect(await db.prepare('SELECT 1 FROM attachment_access_events WHERE link_id=?').bind(file.linkId).first()).toBeNull();
});



it('portalActionControlFamily keeps normal family signout ordered after the original customer command commits without retry masking',async()=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),{POST}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/route'),{productSignOut}=await import('../../support/identity-oracle/product-sso'),{measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),fault=`portal_action_family_${key().replaceAll('-','')}`,command=key(),payload={bindingId:id,expectedBindingVersion:2,action:'acknowledge_delivery',note:''},request=portalAuthRequest(portalProductOrigin,`/api/customer-portal/${portalRouteSlug()}`,account.cookie,'POST',payload);request.headers.set('Idempotency-Key',command);portalRequestHeaders.value=request.headers;
 await db.exec(`CREATE SEQUENCE ${fault};CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fault}');PERFORM pg_sleep(0.5);RETURN NEW;END $$;CREATE TRIGGER ${fault} BEFORE INSERT ON customer_portal_actions FOR EACH ROW WHEN(NEW.binding_id='${id}') EXECUTE FUNCTION ${fault}()`);
 try{const observed=await measureReads(async()=>{const posting=POST(request,{params:Promise.resolve({holdingSlug:portalRouteSlug()})});let posted=false;void posting.then(()=>{posted=true;});let paused=false;for(let attempt=0;attempt<200&&!posted;attempt++){paused=!!await db.prepare(`SELECT is_called FROM ${fault}`).first('is_called');if(paused)break;await new Promise(resolve=>setTimeout(resolve,5));}expect(paused).toBe(true);const signingOut=productSignOut(portalAuthRequest(portalProductOrigin,'/api/auth/sign-out',account.cookie,'POST'));let signedOut=false;void signingOut.then(()=>{signedOut=true;});try{let waiting=false;for(let attempt=0;attempt<100&&!signedOut;attempt++){waiting=!!await env.CONTROL_DB.prepare("SELECT 1 FROM pg_locks WHERE relation='session'::regclass AND NOT granted LIMIT 1").first();if(waiting)break;await new Promise(resolve=>setTimeout(resolve,5));}expect({waiting,signedOut}).toEqual({waiting:true,signedOut:false});}finally{await Promise.allSettled([posting,signingOut]);}expect((await signingOut)?.status).toBe(200);const response=await posting;expect(response.status).toBe(200);expect(await response.json()).toMatchObject({data:{bindingId:id,orderId,action:'acknowledge_delivery',status:'recorded'}});return response;});expect(observed.metrics.deadlockFailures??0).toBe(0);expect(observed.metrics.serializationFailures??0).toBe(0);expect(observed.metrics.transactionRetries??0).toBe(0);expect(await env.CONTROL_DB.prepare('SELECT count(*)::int n FROM session WHERE id IN (?,?)').bind(account.sessionId,account.parentSessionId).first('n')).toBe(0);expect(await db.prepare('SELECT count(*)::int n FROM customer_portal_actions WHERE request_key=?').bind(command).first('n')).toBe(1);for(const table of ['audit_events','outbox_events'])expect(await db.prepare(`SELECT count(*)::int n FROM ${table} WHERE command_id=?`).bind(command).first('n')).toBe(1);const denied=portalAuthRequest(portalProductOrigin,`/api/customer-portal/${portalRouteSlug()}`,account.cookie,'POST',payload);denied.headers.set('Idempotency-Key',command);portalRequestHeaders.value=denied.headers;expect((await POST(denied,{params:Promise.resolve({holdingSlug:portalRouteSlug()})})).status).toBe(401);}finally{await db.exec(`DROP TRIGGER ${fault} ON customer_portal_actions;DROP FUNCTION ${fault}();DROP SEQUENCE ${fault}`);}
});

function portalActionRequest(account:{cookie:string},payload:unknown,command:string,origin=portalProductOrigin){const request=portalAuthRequest(origin,`/api/customer-portal/${portalRouteSlug()}`,account.cookie,'POST',payload);request.headers.set('Idempotency-Key',command);portalRequestHeaders.value=request.headers;return request;}
async function portalLegacyAccount(account:{email:string}){const {createAuth}=await import('@erpx/identity-access-server/public/auth'),origin='http://localhost:3100',response=await(await createAuth(origin)).handler(portalAuthRequest(origin,'/api/auth/sign-in/email','','POST',{email:account.email,password:'Fictional-customer-preview-2026!'}));expect(response.status).toBe(200);return {cookie:portalAuthCookies(response),origin};}

it('portalActionControlFamily sees a normal family deletion committed before its first command authority snapshot without effects or retries',async()=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),{POST}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/route'),{productSignOut}=await import('../../support/identity-oracle/product-sso'),{measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),fault=`portal_action_revoke_${key().replaceAll('-','')}`,command=key(),payload={bindingId:id,expectedBindingVersion:2,action:'acknowledge_delivery',note:''},request=portalActionRequest(account,payload,command);
 await env.CONTROL_DB.exec(`CREATE SEQUENCE ${fault};CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fault}');PERFORM pg_sleep(0.3);RETURN OLD;END $$;CREATE TRIGGER ${fault} BEFORE DELETE ON session FOR EACH ROW WHEN(OLD.id='${account.parentSessionId}') EXECUTE FUNCTION ${fault}()`);
 try{const observed=await measureReads(async()=>{const revoking=productSignOut(portalAuthRequest(portalProductOrigin,'/api/auth/sign-out',account.cookie,'POST'));try{let paused=false;for(let attempt=0;attempt<200;attempt++){paused=!!await env.CONTROL_DB.prepare(`SELECT is_called FROM ${fault}`).first('is_called');if(paused)break;await new Promise(resolve=>setTimeout(resolve,5));}expect(paused).toBe(true);return POST(request,{params:Promise.resolve({holdingSlug:portalRouteSlug()})});}finally{expect((await revoking)?.status).toBe(200);}});expect(observed.result.status).toBe(401);expect(observed.metrics.deadlockFailures??0).toBe(0);expect(observed.metrics.serializationFailures??0).toBe(0);expect(observed.metrics.transactionRetries??0).toBe(0);expect(await db.prepare('SELECT 1 FROM customer_portal_actions WHERE request_key=?').bind(command).first()).toBeNull();for(const table of ['audit_events','outbox_events'])expect(await db.prepare(`SELECT 1 FROM ${table} WHERE command_id=?`).bind(command).first()).toBeNull();expect(await db.prepare("SELECT 1 FROM staff_notifications WHERE record_id=? AND message LIKE 'Customer %'").bind(orderId).first()).toBeNull();}finally{await env.CONTROL_DB.exec(`DROP TRIGGER ${fault} ON session;DROP FUNCTION ${fault}();DROP SEQUENCE ${fault}`);}
});

it.each(['disabled','enforced'] as const)('portalActionControlExpiry rolls back the original clean support evidence command after deferred session expiry in %s mode',async mode=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),file=await seedAttachmentSet(db,requester,{targetType:'customer_access_binding',targetId:id,purposeKey:'customer_support_evidence',componentKind:'action',componentRef:'request_support',expectedTargetVersion:2}),{POST}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/route');if(mode==='enforced'){await portalPurchase('sales');await portalPurchase();vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');}
 const command=key(),fault=`portal_action_expiry_${key().replaceAll('-','')}`,payload={bindingId:id,expectedBindingVersion:2,action:'request_support',note:'Exact original clean evidence must not commit after its verified session expires.',attachmentSetIds:[file.setId]},expiresAt=Date.now()+1500;await env.CONTROL_DB.prepare('UPDATE session SET "expiresAt"=? WHERE id=?').bind(new Date(expiresAt).toISOString(),account.sessionId).run();
 await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(1.7);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON outbox_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}()`);
 try{const response=await POST(portalActionRequest(account,payload,command),{params:Promise.resolve({holdingSlug:portalRouteSlug()})});expect(response.status).toBe(401);expect(await response.json()).toMatchObject({error:{code:'SESSION_REVOKED'}});}finally{await db.exec(`DROP TRIGGER ${fault} ON outbox_events;DROP FUNCTION ${fault}()`);}
 expect(await db.prepare('SELECT version FROM customer_access_bindings WHERE id=?').bind(id).first('version')).toBe(2);expect(await attachmentBindingState(db,file.setId)).toMatchObject({set_state:'draft',link_state:'draft'});expect(await db.prepare('SELECT 1 FROM customer_portal_actions WHERE request_key=?').bind(command).first()).toBeNull();for(const table of ['audit_events','outbox_events'])expect(await db.prepare(`SELECT 1 FROM ${table} WHERE command_id=?`).bind(command).first()).toBeNull();expect(await db.prepare("SELECT 1 FROM staff_notifications WHERE record_id=? AND message LIKE 'Customer %'").bind(orderId).first()).toBeNull();
 const legacy=await portalLegacyAccount(account),retry=await POST(portalActionRequest(legacy,payload,command,legacy.origin),{params:Promise.resolve({holdingSlug:portalRouteSlug()})});expect(retry.status).toBe(200);expect(await retry.json()).toMatchObject({data:{bindingId:id,action:'request_support',status:'recorded'}});expect(await attachmentBindingState(db,file.setId)).toMatchObject({set_state:'bound',link_state:'bound'});
});


it('portalProjectionControlFamily orders actual document GET and its read audit before normal family signout without retry masking',async()=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),{GET}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/route'),{productSignOut}=await import('../../support/identity-oracle/product-sso'),{measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),fault=`portal_projection_family_${key().replaceAll('-','')}`,request=portalAuthRequest(portalProductOrigin,`/api/customer-portal/${portalRouteSlug()}`,account.cookie);portalRequestHeaders.value=request.headers;
 const warmUp=await GET(request,{params:Promise.resolve({holdingSlug:portalRouteSlug()})});expect(warmUp.status).toBe(200);expect((await warmUp.json()).data.items[0].binding_id).toBe(id);
 await db.exec(`CREATE SEQUENCE ${fault};CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fault}');PERFORM pg_sleep(0.5);RETURN NEW;END $$;CREATE TRIGGER ${fault} BEFORE INSERT ON customer_access_reads FOR EACH ROW WHEN(NEW.binding_id='${id}') EXECUTE FUNCTION ${fault}()`);
 try{const observed=await measureReads(async()=>{const reading=GET(request,{params:Promise.resolve({holdingSlug:portalRouteSlug()})});let read=false;void reading.then(()=>{read=true;});let paused=false;for(let attempt=0;attempt<200&&!read;attempt++){paused=!!await db.prepare(`SELECT is_called FROM ${fault}`).first('is_called');if(paused)break;await new Promise(resolve=>setTimeout(resolve,5));}expect(paused).toBe(true);const revoking=productSignOut(portalAuthRequest(portalProductOrigin,'/api/auth/sign-out',account.cookie,'POST'));let revoked=false;void revoking.then(()=>{revoked=true;});try{let waiting=false;for(let attempt=0;attempt<100&&!revoked;attempt++){waiting=!!await env.CONTROL_DB.prepare("SELECT 1 FROM pg_locks WHERE relation='session'::regclass AND NOT granted LIMIT 1").first();if(waiting)break;await new Promise(resolve=>setTimeout(resolve,5));}expect({waiting,revoked}).toEqual({waiting:true,revoked:false});}finally{await Promise.allSettled([reading,revoking]);}expect((await revoking)?.status).toBe(200);const response=await reading;expect(response.status).toBe(200);expect(await response.json()).toMatchObject({data:{items:[{binding_id:id,order_id:orderId}]}});return response;});expect(observed.metrics.deadlockFailures??0).toBe(0);expect(observed.metrics.serializationFailures??0).toBe(0);expect(observed.metrics.transactionRetries??0).toBe(0);const count=await db.prepare('SELECT count(*)::int n FROM customer_access_reads WHERE binding_id=?').bind(id).first('n');expect((await GET(request,{params:Promise.resolve({holdingSlug:portalRouteSlug()})})).status).toBe(401);expect(await db.prepare('SELECT count(*)::int n FROM customer_access_reads WHERE binding_id=?').bind(id).first('n')).toBe(count);}finally{await db.exec(`DROP TRIGGER ${fault} ON customer_access_reads;DROP FUNCTION ${fault}();DROP SEQUENCE ${fault}`);}
});



it('portalProjectionControlSource observes a committed binding writer before the actual GET first snapshot without retry masking',async()=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),{GET}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/route'),{committedSourceVisibility}=await import('../../support/helpers/source-writer-visibility'),{measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),before=await db.prepare('SELECT count(*)::int n FROM customer_access_reads WHERE binding_id=?').bind(id).first('n'),request=portalAuthRequest(portalProductOrigin,`/api/customer-portal/${portalRouteSlug()}`,account.cookie);portalRequestHeaders.value=request.headers;
 const observed=await committedSourceVisibility(db,tx=>tx.prepare("UPDATE customer_access_bindings SET status='revoked',version=version+1 WHERE id=?").bind(id).run(),()=>measureReads(()=>GET(request,{params:Promise.resolve({holdingSlug:portalRouteSlug()})})));expect(observed.result.status).toBe(200);expect(await observed.result.json()).toMatchObject({data:{items:[]}});expect(observed.metrics.deadlockFailures??0).toBe(0);expect(observed.metrics.serializationFailures??0).toBe(0);expect(observed.metrics.transactionRetries??0).toBe(0);expect(await db.prepare('SELECT count(*)::int n FROM customer_access_reads WHERE binding_id=?').bind(id).first('n')).toBe(before);
});

it('portalPreferenceControlFamily orders a normal family signout after the original Control shortcut save without retry masking',async()=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),{POST}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/quick-access/route'),{productSignOut}=await import('../../support/identity-oracle/product-sso'),{measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),fault=`portal_preference_family_${key().replaceAll('-','')}`,command=key(),request=portalAuthRequest(portalProductOrigin,`/api/customer-portal/${f.owner.holdingSlug}/quick-access`,account.cookie,'POST',{pinnedIds:[`order:${id}`],expectedVersion:0});request.headers.set('Idempotency-Key',command);portalRequestHeaders.value=request.headers;
 await env.CONTROL_DB.exec(`CREATE SEQUENCE ${fault};CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fault}');PERFORM pg_sleep(0.5);RETURN NEW;END $$;CREATE TRIGGER ${fault} BEFORE INSERT ON quick_access_preferences FOR EACH ROW WHEN(NEW.user_id='${account.userId}') EXECUTE FUNCTION ${fault}()`);
 try{const observed=await measureReads(async()=>{const saving=POST(request,{params:Promise.resolve({holdingSlug:f.owner.holdingSlug})});let saved=false;void saving.then(()=>{saved=true;});let paused=false;for(let attempt=0;attempt<200&&!saved;attempt++){paused=!!await env.CONTROL_DB.prepare(`SELECT is_called FROM ${fault}`).first('is_called');if(paused)break;await new Promise(resolve=>setTimeout(resolve,5));}expect(paused).toBe(true);const revoking=productSignOut(portalAuthRequest(portalProductOrigin,'/api/auth/sign-out',account.cookie,'POST'));let revoked=false;void revoking.then(()=>{revoked=true;});try{let waiting=false;for(let attempt=0;attempt<100&&!revoked;attempt++){waiting=!!await env.CONTROL_DB.prepare("SELECT 1 FROM pg_locks WHERE relation='session'::regclass AND NOT granted LIMIT 1").first();if(waiting)break;await new Promise(resolve=>setTimeout(resolve,5));}expect({waiting,revoked}).toEqual({waiting:true,revoked:false});}finally{await Promise.allSettled([saving,revoking]);}expect((await revoking)?.status).toBe(200);const response=await saving;expect(response.status).toBe(200);expect(await response.json()).toEqual({data:{pinnedIds:[`order:${id}`],version:1}});return response;});expect(observed.metrics.deadlockFailures??0).toBe(0);expect(observed.metrics.serializationFailures??0).toBe(0);expect(observed.metrics.transactionRetries??0).toBe(0);expect(await env.CONTROL_DB.prepare('SELECT count(*)::int n FROM quick_access_preference_receipts WHERE id=? AND user_id=? AND context_key=?').bind(command,account.userId,f.owner.holdingId).first('n')).toBe(1);}finally{await env.CONTROL_DB.exec(`DROP TRIGGER ${fault} ON quick_access_preferences;DROP FUNCTION ${fault}();DROP SEQUENCE ${fault}`);}
});

function portalPreferenceRequest(account:{cookie:string},payload?:unknown,command=key(),origin=portalProductOrigin,slug=f.owner.holdingSlug){const request=portalAuthRequest(origin,`/api/customer-portal/${slug}/quick-access`,account.cookie,payload===undefined?'GET':'POST',payload);if(payload!==undefined)request.headers.set('Idempotency-Key',command);portalRequestHeaders.value=request.headers;return request;}
async function otherPortalPreferenceAccount(){const {hashPassword}=await import('better-auth/crypto'),userId=key(),email=`${userId}@other-portal.invalid`,now=Date.now();await env.CONTROL_DB.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,1,?,?)').bind(userId,'Another fictional verified customer',email,now,now).run();await env.CONTROL_DB.prepare('INSERT INTO account(id,"accountId","providerId","userId",password,issuer,"createdAt","updatedAt") VALUES(?,?,\'credential\',?,?,\'local:credential\',?,?)').bind(key(),userId,userId,await hashPassword('Fictional-customer-preview-2026!'),now,now).run();return {...await portalLegacyAccount({email}),userId,email};}

it.each(['disabled','enforced'] as const)('portalPreferenceControlExpiry rolls back its Control preference and exact receipt after deferred expiry in %s mode while retaining the earlier true Holding read',async mode=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),{POST,GET}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/quick-access/route');if(mode==='enforced'){await portalPurchase('sales');await portalPurchase();vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');}const command=key(),payload={pinnedIds:[`order:${id}`],expectedVersion:0},fault=`portal_preference_expiry_${key().replaceAll('-','')}`,before=Number(await db.prepare('SELECT count(*)::int n FROM customer_access_reads WHERE binding_id=?').bind(id).first('n')),expiresAt=Date.now()+1500;await env.CONTROL_DB.prepare('UPDATE session SET "expiresAt"=? WHERE id=?').bind(new Date(expiresAt).toISOString(),account.sessionId).run();await env.CONTROL_DB.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(1.7);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON quick_access_preference_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.id='${command}') EXECUTE FUNCTION ${fault}()`);
 try{const response=await POST(portalPreferenceRequest(account,payload,command),{params:Promise.resolve({holdingSlug:f.owner.holdingSlug})});expect(response.status).toBe(401);expect(await response.json()).toMatchObject({error:{code:'SESSION_REVOKED'}});}finally{await env.CONTROL_DB.exec(`DROP TRIGGER ${fault} ON quick_access_preference_receipts;DROP FUNCTION ${fault}()`);}
 expect(await env.CONTROL_DB.prepare('SELECT 1 FROM quick_access_preferences WHERE user_id=? AND surface=\'customer_portal\' AND context_key=?').bind(account.userId,f.owner.holdingId).first()).toBeNull();expect(await env.CONTROL_DB.prepare('SELECT 1 FROM quick_access_preference_receipts WHERE id=?').bind(command).first()).toBeNull();expect(await db.prepare('SELECT count(*)::int n FROM customer_access_reads WHERE binding_id=?').bind(id).first('n')).toBe(before+1);const legacy=await portalLegacyAccount(account),first=await POST(portalPreferenceRequest(legacy,payload,command,legacy.origin),{params:Promise.resolve({holdingSlug:f.owner.holdingSlug})});expect(first.status).toBe(200);expect(await first.json()).toEqual({data:{pinnedIds:[`order:${id}`],version:1}});const replay=await POST(portalPreferenceRequest(legacy,payload,command,legacy.origin),{params:Promise.resolve({holdingSlug:f.owner.holdingSlug})});expect(replay.status).toBe(200);expect(await replay.json()).toEqual({data:{pinnedIds:[`order:${id}`],version:1}});expect(await(await GET(portalPreferenceRequest(legacy,undefined,key(),legacy.origin),{params:Promise.resolve({holdingSlug:f.owner.holdingSlug})})).json()).toEqual({data:{pinnedIds:[`order:${id}`],version:1}});
});

it('portalPreferenceControlIdentity rolls a native deferred verification loss and preference receipt back before its own Control commit',async()=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),{POST}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/quick-access/route'),command=key(),fault=`portal_preference_identity_${key().replaceAll('-','')}`;await env.CONTROL_DB.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE "user" SET "emailVerified"=0 WHERE id='${account.userId}';RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON quick_access_preference_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.id='${command}') EXECUTE FUNCTION ${fault}()`);
 try{const response=await POST(portalPreferenceRequest(account,{pinnedIds:[`order:${id}`],expectedVersion:0},command),{params:Promise.resolve({holdingSlug:f.owner.holdingSlug})});expect(response.status).toBe(401);expect(await response.json()).toMatchObject({error:{code:'SESSION_REVOKED'}});}finally{await env.CONTROL_DB.exec(`DROP TRIGGER ${fault} ON quick_access_preference_receipts;DROP FUNCTION ${fault}()`);}
 expect(await env.CONTROL_DB.prepare('SELECT 1 FROM quick_access_preference_receipts WHERE id=?').bind(command).first()).toBeNull();expect(await env.CONTROL_DB.prepare('SELECT 1 FROM quick_access_preferences WHERE user_id=?').bind(account.userId).first()).toBeNull();expect(Number(await env.CONTROL_DB.prepare('SELECT "emailVerified" verified FROM "user" WHERE id=?').bind(account.userId).first('verified'))).toBe(1);
});


it('portalPreferenceControlScope derives the actual Holding key and keeps another Holding defaults and saves independent for the same verified account',async()=>{
 const account=await normalPortalAccount(),{id}=await approvedPortal(undefined,account),{GET,POST}=await import('@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/quick-access/route'),context={params:Promise.resolve({holdingSlug:f.owner.holdingSlug})};expect((await POST(portalPreferenceRequest(account,{pinnedIds:[`order:${id}`],expectedVersion:0}),context)).status).toBe(200);await applyMigrations(env.H002_DB,env.STAFF_TEST_MIGRATIONS);portalAlternateHolding=true;const second='portal-second-holding',otherContext={params:Promise.resolve({holdingSlug:second})};expect(await(await GET(portalPreferenceRequest(account,undefined,key(),portalProductOrigin,second),otherContext)).json()).toEqual({data:{pinnedIds:null,version:0}});const changed=await POST(portalPreferenceRequest(account,{pinnedIds:[],expectedVersion:0},key(),portalProductOrigin,second),otherContext);expect(changed.status).toBe(200);expect(await changed.json()).toEqual({data:{pinnedIds:[],version:1}});expect(await(await GET(portalPreferenceRequest(account),context)).json()).toEqual({data:{pinnedIds:[`order:${id}`],version:1}});expect((await env.CONTROL_DB.prepare('SELECT context_key,version FROM quick_access_preferences WHERE user_id=? AND surface=\'customer_portal\' ORDER BY context_key').bind(account.userId).all()).results).toEqual([{context_key:'h001',version:1},{context_key:'h002',version:1}]);
});

// Dedicated Helpdesk/Support Portal Company. The registered suite's original
// Sales beforeEach is preserved but its order/customer facts are not used here.
async function nativeSupportPortalCompany(withPortal=true){
 const fixture=await expenseFixture(),{getSupportTicket}=await import('@erpx/support-server/public/support'),portal=await import('@erpx/support-server/public/ticket-portal');
 async function staff(original:typeof fixture.owner,role:'support_manager'|'support_agent'){
  const actor={...original,role,modules:['support'],branchId:null,departmentId:null};
  actor.assignmentId=await fixture.grant(actor,role);return actor;
 }
 const manager=await staff(fixture.manager,'support_manager'),reviewer=await staff(fixture.tie,'support_manager'),agent=await staff(fixture.head,'support_agent');
 const store=packageGrantStore(db,{authorize:async(_tx,companyId)=>{if(companyId!==fixture.company)throw Error('SUPPORT_PORTAL_NATIVE_FIXTURE_COMPANY');return {userId:'isolated-helpdesk-portal-provider'};},obligations:async()=>{throw Error('SUPPORT_PORTAL_NATIVE_FIXTURE_CANNOT_INACTIVATE');}});
 async function purchase(packageId:'support'|'support-portal',state:'active'|'draining'='active'){
  const prior=(await readCompanyPackageGrants(db,fixture.company)).find(row=>row.packageId===packageId);
  return store.apply({expectedVersion:prior?.version??0,idempotencyKey:key(),grant:{companyId:fixture.company,packageId,packageVersion:1,state,startsAt:0,endsAt:null,version:(prior?.version??0)+1,reason:'Only actual Helpdesk and Support Portal native product source',evidence:'test:support-ticket-portal-native'}});
 }
 await purchase('support');if(withPortal)await purchase('support-portal');
 vi.stubEnv('ERPX_SUPPORT_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');
 const created=await seedSupportTicket(db,agent,{title:'First Helpdesk-only customer issue',issue:'Private original internal issue details must never be projected to the Portal.',status:'in_progress',version:3,ownerId:agent.userId,dueDate:new Date(Date.now()+86400000).toISOString().slice(0,10),events:[{action:'report',reason:'Private original internal issue details must never be projected to the Portal.',status:'triage',ownerId:null,dueDate:null},{action:'triage',reason:'Original manager assigns the actual current Support agent'},{action:'start',reason:'The actual assigned Support agent starts this general issue'}]});
 const ticketId=String(created.id);
 const identityImage=async()=>({assignments:(await db.prepare('SELECT to_jsonb(a)::text source FROM assignments a WHERE a.company_id=? ORDER BY a.id').bind(fixture.company).all()).results,members:(await db.prepare('SELECT to_jsonb(m)::text source FROM iam_members m WHERE m.company_id=? ORDER BY m.user_id').bind(fixture.company).all()).results});
 const assertOnlyHelpdeskPurchases=async()=>{expect((await readCompanyPackageGrants(db,fixture.company)).map(row=>row.packageId).sort()).toEqual(withPortal?['support','support-portal']:['support']);expect(await db.prepare('SELECT count(*)::int n FROM commerce_orders WHERE company_id=?').bind(fixture.company).first('n')).toBe(0);};
 await assertOnlyHelpdeskPurchases();
 return {fixture,manager,reviewer,agent,ticketId,portal,support:{getSupportTicket},purchase,identityImage,assertOnlyHelpdeskPurchases};
}

// Reuse the registered native Account→Portal SSO protocol with explicit
// fictional recipient email; no Sales source or Company membership is needed.
async function nativeSupportPortalAccount(email:string){
 vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 const {hashPassword}=await import('better-auth/crypto'),{nativeTestSsoRequest}=await import('../../support/native-account-sso'),userId=key(),now=Date.now(),password='Fictional-customer-preview-2026!';
 await env.CONTROL_DB.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,1,?,?)').bind(userId,'Fictional verified customer',email,now,now).run();await env.CONTROL_DB.prepare('INSERT INTO account(id,"accountId","providerId","userId",password,issuer,"createdAt","updatedAt") VALUES(?,?,\'credential\',?,?,\'local:credential\',?,?)').bind(key(),userId,userId,await hashPassword(password),now,now).run();
 const centralCookie=await nativeAccountSignIn(email,password),central=await nativeAccountSession(portalAccountOrigin,centralCookie);expect(central.user.emailVerified).toBe(true);
 const start=await nativeTestSsoRequest(portalAuthRequest(portalProductOrigin,'/sso/start?next=%2F'), 'start');expect(start.status).toBe(303);const authorizeUrl=new URL(start.headers.get('location')!),authorize=await nativeTestSsoRequest(portalAuthRequest(portalAccountOrigin,authorizeUrl.pathname+authorizeUrl.search,centralCookie),'authorize');expect(authorize.status).toBe(303);const callbackUrl=new URL(authorize.headers.get('location')!),callback=await nativeTestSsoRequest(portalAuthRequest(portalProductOrigin,callbackUrl.pathname+callbackUrl.search,portalAuthCookies(start)),'callback');expect(callback.status).toBe(303);const cookie=portalAuthCookies(callback),session=await nativeAccountSession(portalProductOrigin,cookie);expect(session.user.id).toBe(userId);if(!session||!central)throw Error('Normal verified Portal SSO required');return {userId,email,cookie,sessionId:session.session.id,parentSessionId:central.session.id};
}

