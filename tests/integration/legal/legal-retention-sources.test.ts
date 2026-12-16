import {beforeAll,beforeEach,afterEach,expect,it,vi} from 'vitest';
import {PDFDocument} from 'pdf-lib';
import {mkdtemp,mkdir,readdir,symlink,rm} from 'node:fs/promises';
import {resolve,join} from 'node:path';
import {env,applyMigrations} from "../../support/runtime-env";
import {seedExpenseCompany} from "../../../fixtures/expenses/company";
import {legalCommand,detail} from "@erpx/legal-server/public/legal/service";
import {uploadDocument} from "@erpx/legal-server/public/legal/documents";
import {retentionCommand,retentionView} from "@erpx/legal-server/public/legal/retention";
import {LocalFileStore} from "@erpx/platform-runtime-server/adapters/runtime/filesystem";
import {createAttachmentSet,linkExistingAttachment} from "@erpx/files-server/public/attachments/service";
import {withdrawSeededAttachment} from "../../support/helpers/attachment-v2";
import {packageGrantStore,readCompanyPackageGrants,packageGrantRevision} from '@erpx/commercial-server/public/package-grants';
import {createHash} from 'node:crypto';
import type {SqlDatabase} from "@erpx/platform-runtime-server/adapters/runtime/types";
import {withPackageSettlementSources,packageSettlementSource} from '@erpx/commercial-server/public/package-settlement-sources';
import {requiresPackageSettlementReview} from '@erpx/commercial-server/domain/packages';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import lockContract from "../../../modules/legal/server/src/adapters/legal-lock-plan-sources.json" with {type:'json'};
import obligationContract from "../../../modules/legal/server/src/adapters/package-obligation-plan-sources.json" with {type:'json'};
import {migrateDatabase} from '@erpx/platform-runtime-server/adapters/runtime/migrations';
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({runtimeEnv:async()=>env}));
vi.mock("@erpx/files-server/public/attachments/scanner",()=>({attachmentScannerReadiness:async()=>({enabled:true,ready:true,engine:'retention scanner fixture',definitionUpdatedAt:Date.now(),error:null}),scanAttachmentBytes:async()=>({clean:true,signature:null,engine:'retention scanner fixture',definitionUpdatedAt:Date.now()})}));
vi.mock("@erpx/files-server/public/attachments/preview",()=>({attachmentPreviewReadiness:async()=>({ready:true,error:null}),detectedAttachmentMediaType:(_bytes:Uint8Array,type:string)=>type,sanitizedAttachmentPreview:async()=>null}));
const db=env.H001_DB,key=()=>crypto.randomUUID();let f:Awaited<ReturnType<typeof seedExpenseCompany>>,files:LocalFileStore;
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);await applyMigrations(env.CONTROL_DB,env.CONTROL_TEST_MIGRATIONS);});
beforeEach(async()=>{f=await seedExpenseCompany(db,env.H001_FILES);f.manager=await f.member('retention-author','legal_manager');f.tie=await f.member('retention-reviewer','legal_manager');files=new LocalFileStore(env.H001_FILES.root,db);await legalCommand(db,f.manager,{action:'settings',enabled:true},key());vi.stubEnv('ERPX_ATTACHMENTS_V2','true');});
afterEach(()=>vi.unstubAllEnvs());
const act=async(id:string,action:string,extra:Record<string,unknown>={},actor=f.manager)=>legalCommand(db,actor,{id,action,expectedVersion:(await detail(db,actor,id)).item.version,...extra},key());
const retain=async(id:string,action:string,extra:Record<string,unknown>={},actor=f.manager)=>retentionCommand(db,actor,{id,action,expectedVersion:(await detail(db,actor,id)).item.version,reason:'Synthetic isolated retention decision',...extra},key());
/** Native-seeding assertion: approval seeds the destruction row for the native legal-destruction-worker; TS no longer drains or deletes bytes. */
async function seeded(id:string,manifest:unknown,database:typeof db=db){
 const row=await database.prepare('SELECT state,attempts,manifest,approved_by FROM legal_destructions WHERE id=?').bind(id).first<{state:string;attempts:number;manifest:unknown;approved_by:string}>();
 expect(row?.state).toBe('approved');expect(row?.attempts).toBe(0);
 const normalize=(v:unknown)=>typeof v==='string'?JSON.parse(v):v;expect(normalize(row!.manifest)).toEqual(normalize(manifest));return row!;
}
async function original(){
 const item=await legalCommand(db,f.manager,{action:'create',item:{kind:'request',title:'Disposable original fixture',ownerId:f.manager.userId,data:{requestType:'Synthetic test',question:'Dispose only this independently reviewed fixture'}}},key());await act(item.id,'member',{userId:f.tie.userId,access:'edit'});
 const pdf=await PDFDocument.create();pdf.addPage();await uploadDocument(db,files,f.manager,item.id,(await detail(db,f.manager,item.id)).item.version,'Retained original.pdf','application/pdf',await pdf.save(),key());
 const document=(await detail(db,f.manager,item.id)).documents[0],source=await db.prepare('SELECT object_key,source_state,bytes FROM attachments WHERE id=?').bind(document.attachment_source_id).first<{object_key:string;source_state:string;bytes:number}>();expect(source).toBeTruthy();expect(source!.object_key.startsWith('legal/')).toBe(false);
 return {id:item.id,document,source:source!};
}
async function eligible(id:string){
 for(const state of ['review','approval'])await act(id,'transition',{state,reason:'Synthetic closure review'});await act(id,'transition',{state:'approved',reason:'Independent synthetic closure approval'},f.tie);for(const state of ['active','completed'])await act(id,'transition',{state,reason:'Synthetic completion'});
 // Fixture-only historical close time; no operational retention rule is shortened.
 await db.prepare('UPDATE legal_items SET updated_at=? WHERE id=?').bind(Date.now()-3*86_400_000,id).run();
 const policyId=key();await retentionCommand(db,f.manager,{action:'retention.policy',name:'One day synthetic training data',days:1,reason:'Synthetic Company policy only'},policyId);await retentionCommand(db,f.tie,{action:'retention.approve-policy',policyId,policyVersion:1,reason:'Independent synthetic policy review'},key());await retain(id,'retention.assign',{policyId});
}
it('protects canonical original bytes under native holds and seeds the approved manifest for the native destruction worker without duplicate disposal or quota',async()=>{
 const r=await original();await eligible(r.id);await act(r.id,'hold.create',{reason:'Preserve native File Sources original'});
 await expect(files.delete(r.source.object_key)).rejects.toThrow('LEGAL_HOLD_BLOCKS_FILE_MUTATION');await expect(files.put(r.source.object_key,'Changed original')).rejects.toThrow('LEGAL_HOLD_BLOCKS_FILE_MUTATION');await expect(retain(r.id,'retention.request')).rejects.toThrow();
 const hold=(await detail(db,f.manager,r.id)).holds[0];await act(r.id,'hold.request-release',{holdId:hold.id,reason:'Synthetic preservation has ended'});await act(r.id,'hold.release',{holdId:hold.id,reason:'Independent preservation release'},f.tie);await retain(r.id,'retention.request');const request=(await retentionView(db,f.manager,r.id)).requests[0];
 await expect(retain(r.id,'retention.approve',{requestId:request.id,confirmation:request.id})).rejects.toMatchObject({code:'LEGAL_INDEPENDENT_REVIEW'});await retain(r.id,'retention.approve',{requestId:request.id,confirmation:request.id},f.tie);
 await seeded(request.id,request.manifest);
 expect(await files.head(r.source.object_key)).toBeTruthy();expect(await db.prepare('SELECT source_state FROM attachments WHERE id=?').bind(r.document.attachment_source_id).first('source_state')).toBe('available');expect(await db.prepare("SELECT count(*) n FROM attachment_storage_ledger WHERE attachment_id=? AND state='stored'").bind(r.document.attachment_source_id).first('n')).toBe(1);
 expect(await db.prepare('SELECT 1 FROM legal_disposals WHERE document_id=?').bind(r.document.id).first()).toBeNull();expect(await db.prepare("SELECT count(*) n FROM legal_events WHERE item_id=? AND action='retention.destroyed'").bind(r.id).first('n')).toBe(0);expect(await db.prepare("SELECT count(*) n FROM attachment_events WHERE attachment_id=? AND action='source.bytes_deleted'").bind(r.document.attachment_source_id).first('n')).toBe(0);
});
it('refuses destruction of an original reused by another native owner until the independent manifest can include only unshared sources',async()=>{
 const r=await original(),other=await legalCommand(db,f.manager,{action:'create',item:{kind:'matter',title:'Another live evidence owner',ownerId:f.manager.userId,data:{parties:'Synthetic Company A parties'}}},key());
 const set=await createAttachmentSet(db,f.manager,{targetType:'legal_item',targetId:other.id,componentKind:'record',purposeKey:'legal_document',expectedTargetVersion:1},key());const linked=await linkExistingAttachment(db,f.manager,set.id,{sourceLinkId:r.document.attachment_link_id!},key());
 await eligible(r.id);await expect(retain(r.id,'retention.request')).rejects.toThrow('LEGAL_DESTRUCTION_SOURCE_SHARED');expect(await files.head(r.source.object_key)).toBeTruthy();
 await withdrawSeededAttachment(db,f.manager,linked.attachmentLinkId,'Synthetic evidence reuse withdrawn before retention',key());await retain(r.id,'retention.request');expect((await retentionView(db,f.manager,r.id)).requests).toHaveLength(1);
});
it('retains immutable approved manifests and refuses keys or original checksums outside the selected Legal owner',async()=>{
 const r=await original();await eligible(r.id);await retain(r.id,'retention.request');const request=(await retentionView(db,f.manager,r.id)).requests[0];await expect(db.prepare("UPDATE legal_destructions SET manifest='{}'::jsonb WHERE id=?").bind(request.id).run()).rejects.toThrow('LEGAL_DESTRUCTION_EVIDENCE_IMMUTABLE');
 const manifest=(typeof request.manifest==='string'?JSON.parse(request.manifest):request.manifest) as {canonicalSources:unknown[];documents:{checksum:string}[]};expect(manifest.canonicalSources).toHaveLength(1);expect(manifest.documents[0].checksum).toBe(r.document.checksum);await retain(r.id,'retention.approve',{requestId:request.id,confirmation:request.id},f.tie);
 await expect(files.destroyPreserved(['foreign-owner-key'],{database:db,destructionId:request.id})).rejects.toThrow('LEGAL_DESTRUCTION_NOT_AUTHORIZED');expect(await files.head(r.source.object_key)).toBeTruthy();
});

async function purchase(state:'active'|'draining'='active'){
 const prior=(await readCompanyPackageGrants(db,f.company)).find(row=>row.packageId==='legal');
 return packageGrantStore(db,{authorize:async()=>({userId:'isolated-retention-provider'}),obligations:async()=>{throw Error('Use actual retained Legal owner obligations');}}).apply({expectedVersion:prior?.version??0,idempotencyKey:key(),grant:{companyId:f.company,packageId:'legal',packageVersion:1,state,startsAt:0,endsAt:null,version:(prior?.version??0)+1,reason:'Actual isolated retained Legal source',evidence:'test:legal-retention-authority'}});
}
// Step B: run the closed owner contracts executed by the landed Rust
// settlement arm (lock + package-obligations read) on this unit instead of
// importing the TS bridges removed in Step C. Scope, lock-required and
// revision semantics mirror modules/legal/server/src/adapters/package_obligations.rs.
const lockSql=lockContract['legal_lock_package_obligations'],readSql=obligationContract.sql,locked=new WeakMap<SqlDatabase,string>();
async function lockLegalSources(lock:Parameters<typeof packageSettlementSource>[1]){const {database,companyId}=packageSettlementSource(db,lock);await database.prepare(lockSql).run();locked.set(database,companyId);}
async function legalObligationsRead(tx:SqlDatabase,input:{companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number}){db.assertActiveTransaction(tx);if(locked.get(tx)!==input.companyId)throw Error('LEGAL_PACKAGE_OBLIGATION_SOURCE_REQUIRED');if(input.moduleId!=='legal'||input.packageId!=='legal'||input.packageVersion!==1||!input.companyId||input.companyId.length>200||!Number.isSafeInteger(input.now)||input.now<0)throw Error('LEGAL_PACKAGE_OBLIGATION_SCOPE_REQUIRED');const facts=(await tx.prepare(readSql).bind(input.companyId,input.now).all<{kind:string;id:string;fact:string}>()).results;return {companyId:input.companyId,packageId:input.packageId,moduleId:'legal' as const,observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.length};}
async function legalObligationsTotal(database:SqlDatabase,companyId:string,packageId:string){const current=(await readCompanyPackageGrants(database,companyId)).find(grant=>grant.packageId===packageId);if(!current)throw new Error('PACKAGE_GRANT_REQUIRED');if(packageId!=='legal')throw new Error('PACKAGE_OBLIGATION_SOURCES_REQUIRED');return (await legalObligationsRead(database,{companyId,packageId,packageVersion:current.packageVersion,moduleId:'legal',now:Date.now()})).outstanding;}
async function withdraw(){return withPackageSettlementSources(db,f.company,[lock=>lockLegalSources(lock)],async tx=>{
 const before=await readCompanyPackageGrants(tx,f.company),grants=before,prior=grants.find(row=>row.packageId==='legal')!,store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-retention-provider'}),obligations:(database,companyId,packageId)=>legalObligationsTotal(database,companyId,packageId)});
 const result=await store.batch.applyIn(tx,{companyId:f.company,expectedRevision:packageGrantRevision(f.company,grants),idempotencyKey:key(),changes:[{expectedVersion:prior.version,grant:{...prior,state:'inactive',version:prior.version+1,reason:'Complete actual Legal obligations before withdrawal',evidence:'test:legal-retention-inactive'}}]},async()=>{});
 await flushFinanceDeferredEffects(tx);const after=await readCompanyPackageGrants(tx,f.company),previous=before.find(grant=>grant.packageId==='legal')??null,current=after.find(grant=>grant.packageId==='legal');
 if(current&&current.version!==previous?.version&&requiresPackageSettlementReview(previous,current)){const observation=await legalObligationsRead(tx,{companyId:f.company,packageId:'legal',packageVersion:previous?.packageVersion??current.packageVersion,moduleId:'legal',now:Date.now()});if(observation.outstanding!==0)throw new Error('PACKAGE_OBLIGATIONS_REMAIN');}
 return result;
});}
async function approvedOriginal(){const r=await original();await eligible(r.id);await retain(r.id,'retention.request');const request=(await retentionView(db,f.manager,r.id)).requests[0];await retain(r.id,'retention.approve',{requestId:request.id,confirmation:request.id},f.tie);return {...r,request};}
it('performs mandated retained duties after real inactive withdrawal and seeds the approved destruction for native execution',async()=>{
 await purchase();vi.stubEnv('ERPX_LEGAL_PACKAGE_ENFORCEMENT','enforced');const r=await original();await eligible(r.id);await purchase('draining');await withdraw();expect((await readCompanyPackageGrants(db,f.company))[0].state).toBe('inactive');
 await expect(legalCommand(db,f.manager,{action:'create',item:{kind:'request',title:'New work is not retained duty',ownerId:f.manager.userId,data:{requestType:'Synthetic',question:'Create a new business request'}}},key())).rejects.toMatchObject({code:'PACKAGE_INACTIVE'});
 await expect(retentionCommand(db,f.manager,{action:'retention.policy',name:'New commercial policy',days:1,reason:'New policy is not retained duty'},key())).rejects.toMatchObject({code:'PACKAGE_INACTIVE'});
 await act(r.id,'hold.create',{reason:'Mandatory retained source preservation after withdrawal'});const hold=(await detail(db,f.manager,r.id)).holds[0];await expect(files.delete(r.source.object_key)).rejects.toThrow('LEGAL_HOLD_BLOCKS_FILE_MUTATION');await act(r.id,'hold.request-release',{holdId:hold.id,reason:'Retained preservation review complete'});await act(r.id,'hold.release',{holdId:hold.id,reason:'Independent retained preservation release'},f.tie);
 await retain(r.id,'retention.request');const request=(await retentionView(db,f.manager,r.id)).requests[0];await retain(r.id,'retention.approve',{requestId:request.id,confirmation:request.id},f.tie);
 const authorization=await db.prepare('SELECT * FROM legal_retention_execution_authorizations WHERE destruction_id=?').bind(request.id).first<{actor_id:string;authority_json:string;source_hash:string}>();expect(authorization?.actor_id).toBe(f.tie.userId);expect(JSON.parse(authorization!.authority_json).iam.queuedAssignmentVersion).toBe(1);await expect(db.prepare("UPDATE legal_retention_execution_authorizations SET actor_id='replacement' WHERE destruction_id=?").bind(request.id).run()).rejects.toThrow('LEGAL_RETENTION_EXECUTION_AUTHORIZATION_IMMUTABLE');
 await seeded(request.id,request.manifest);
 expect(await files.head(r.source.object_key)).toBeTruthy();expect(await db.prepare('SELECT approved_by FROM legal_destructions WHERE id=?').bind(request.id).first('approved_by')).toBe(f.tie.userId);expect(await db.prepare('SELECT 1 FROM legal_disposals WHERE document_id=?').bind(r.document.id).first()).toBeNull();
 expect(await db.prepare('SELECT count(*) n FROM legal_retention_execution_authorizations WHERE destruction_id=?').bind(request.id).first('n')).toBe(1);
});
it.each(['assignment-version','source-version','private-membership','hold'] as const)('keeps retained destruction seeded and bytes intact after current %s changes',async change=>{
 await purchase();vi.stubEnv('ERPX_LEGAL_PACKAGE_ENFORCEMENT','enforced');const r=await approvedOriginal();
 if(change==='assignment-version')await db.prepare('UPDATE assignments SET version=version+1 WHERE id=?').bind(f.tie.assignmentId).run();
 if(change==='source-version')await db.prepare("UPDATE legal_items SET title='Actual independently changed retained source',version=version+1 WHERE id=?").bind(r.id).run();
 if(change==='private-membership')await db.prepare('DELETE FROM legal_members WHERE item_id=? AND user_id=?').bind(r.id,f.tie.userId).run();
 if(change==='hold')await act(r.id,'hold.create',{reason:'Actual retained hold after original authorization'});
 await seeded(r.request.id,r.request.manifest);expect(await files.head(r.source.object_key)).toBeTruthy();expect(await db.prepare('SELECT 1 FROM legal_disposals WHERE document_id=?').bind(r.document.id).first()).toBeNull();
 expect(await db.prepare('SELECT approved_by FROM legal_destructions WHERE id=?').bind(r.request.id).first('approved_by')).toBe(f.tie.userId);
});
it('seeds queued IAM destruction without flushing IAM changes or deleting bytes before native execution',async()=>{
 await purchase();vi.stubEnv('ERPX_LEGAL_PACKAGE_ENFORCEMENT','enforced');const r=await approvedOriginal();
 await seeded(r.request.id,r.request.manifest);
 expect(await files.head(r.source.object_key)).toBeTruthy();expect(await db.prepare('SELECT revoked_at FROM assignments WHERE id=?').bind(f.tie.assignmentId).first('revoked_at')).toBeNull();expect(await db.prepare('SELECT 1 FROM legal_disposals WHERE document_id=?').bind(r.document.id).first()).toBeNull();expect(await db.prepare('SELECT started_at FROM legal_destructions WHERE id=?').bind(r.request.id).first('started_at')).toBeNull();
});
it('preserves legacy approvals without guessing queued authority; destruction remains seeded for the native worker',async()=>{
 const r=await approvedOriginal();expect(await db.prepare('SELECT 1 FROM legal_retention_execution_authorizations WHERE destruction_id=?').bind(r.request.id).first()).toBeNull();await purchase();vi.stubEnv('ERPX_LEGAL_PACKAGE_ENFORCEMENT','enforced');await seeded(r.request.id,r.request.manifest);expect(await files.head(r.source.object_key)).toBeTruthy();expect(await db.prepare('SELECT approved_by FROM legal_destructions WHERE id=?').bind(r.request.id).first('approved_by')).toBe(f.tie.userId);expect(await db.prepare('SELECT 1 FROM legal_retention_execution_authorizations WHERE destruction_id=?').bind(r.request.id).first()).toBeNull();
});
it.each(['revoked-session','changed-work-context'] as const)('keeps destruction seeded under the original queued %s without deleting bytes',async change=>{
 await purchase();vi.stubEnv('ERPX_LEGAL_PACKAGE_ENFORCEMENT','enforced');const originalSession=key(),bindSession=async(sessionId:string)=>{f.tie={...f.tie,authority:{sessionId,revision:1,assignmentVersion:1}};await db.prepare('INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES(?,?,?,?,1,1,?,?)').bind(sessionId,f.tie.userId,f.company,f.tie.assignmentId,Date.now()+60_000,Date.now()).run();};await bindSession(originalSession);const r=await approvedOriginal();
 if(change==='revoked-session')await db.prepare('INSERT INTO iam_revoked_sessions(session_id,company_id,user_id,revoked_at) VALUES(?,?,?,?)').bind(originalSession,f.company,f.tie.userId,Date.now()).run();else await db.prepare('UPDATE active_work_contexts SET revision=revision+1 WHERE session_id=? AND company_id=?').bind(originalSession,f.company).run();
 await seeded(r.request.id,r.request.manifest);expect(await files.head(r.source.object_key)).toBeTruthy();expect(await db.prepare('SELECT count(*) n FROM legal_retention_execution_authorizations WHERE destruction_id=?').bind(r.request.id).first('n')).toBe(1);
 const snapshots=(await db.prepare('SELECT authority_json FROM legal_retention_execution_authorizations WHERE destruction_id=? ORDER BY item_version').bind(r.request.id).all<{authority_json:string}>()).results.map(row=>(JSON.parse(row.authority_json) as {authority:{sessionId:string}}).authority.sessionId);expect(snapshots).toEqual([originalSession]);
});
it('upgrades populated retention journals additively with no inferred actors, manifest changes, grants or release activation',async()=>{
 const temporary=await mkdtemp(resolve('.runtime/tests/legal-retention-upgrade-')),upgraded=env.H002_DB;
 try{await mkdir(join(temporary,'holding-write'));for(const file of await readdir('migrations/postgres/holding-write'))if(file.endsWith('.sql')&&Number(file.split('_')[0])<1049)await symlink(resolve('migrations/postgres/holding-write',file),join(temporary,'holding-write',file));await migrateDatabase(upgraded,'holding-write',temporary);
  await upgraded.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES('retention-upgrade-company','company','retention-upgrade-company','Retention upgrade','retention-upgrade-company')").run();
  await upgraded.prepare("INSERT INTO legal_items(id,company_id,kind,title,state,classification,owner_id,country,jurisdiction,language,currency,timezone,priority,created_by,created_at,updated_at) VALUES('retention-upgrade-item','retention-upgrade-company','request','Populated retained source','completed','confidential','legacy-requester','TH','Thailand','th','THB','Asia/Bangkok','normal','legacy-requester',1,1)").run();
  await upgraded.prepare("INSERT INTO legal_requests(item_id,data) VALUES('retention-upgrade-item','{}')").run();
  await upgraded.prepare("INSERT INTO legal_retention_policies(id,company_id,name,days,basis,state,created_by,approved_by,version,created_at) VALUES('retention-upgrade-policy','retention-upgrade-company','Original approved policy',1,'Original mandated retention','approved','legacy-requester','legacy-reviewer',2,1)").run();
  const manifest=JSON.stringify({keys:[],documents:[],uploads:[],canonicalSources:[]});await upgraded.prepare("INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,approved_by,state,reason,manifest,created_at,approved_at,started_at,attempts) VALUES('retention-upgrade-journal','retention-upgrade-item','retention-upgrade-policy',2,'legacy-requester','legacy-reviewer','executing','Original independently reviewed duty',?::jsonb,1,2,3,1)").bind(manifest).run();
  await upgraded.prepare("INSERT INTO legal_items(id,company_id,kind,title,state,classification,owner_id,country,jurisdiction,language,currency,timezone,priority,created_by,created_at,updated_at) VALUES('retention-compat-item','retention-upgrade-company','request','Existing default-disabled journal','completed','confidential','legacy-requester','TH','Thailand','th','THB','Asia/Bangkok','normal','legacy-requester',1,1)").run();await upgraded.prepare("INSERT INTO legal_requests(item_id,data) VALUES('retention-compat-item','{}')").run();await upgraded.prepare("INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,approved_by,state,reason,manifest,created_at,approved_at,started_at,attempts) VALUES('retention-compat-journal','retention-compat-item','retention-upgrade-policy',2,'legacy-requester','legacy-reviewer','executing','Existing default-disabled execution',?::jsonb,0,1,2,1)").bind(manifest).run();
  expect(await upgraded.prepare("SELECT to_regclass('legal_retention_execution_authorizations') present").first('present')).toBeNull();expect(await upgraded.prepare("SELECT state FROM legal_destructions WHERE id='retention-compat-journal'").first('state')).toBe('executing');
  const before=await upgraded.prepare("SELECT to_jsonb(x)::text image FROM legal_destructions x WHERE id='retention-upgrade-journal'").first('image'),roles=await upgraded.prepare('SELECT count(*) n FROM assignments').first('n');await migrateDatabase(upgraded,'holding-write');
  expect(await upgraded.prepare("SELECT to_jsonb(x)::text image FROM legal_destructions x WHERE id='retention-upgrade-journal'").first('image')).toBe(before);expect(await upgraded.prepare('SELECT count(*) n FROM legal_retention_execution_authorizations').first('n')).toBe(0);expect(await upgraded.prepare('SELECT count(*) n FROM assignments').first('n')).toBe(roles);expect(await upgraded.prepare("SELECT count(*) n FROM company_package_grants WHERE company_id='retention-upgrade-company'").first('n')).toBe(0);expect(await upgraded.prepare("SELECT count(*) n FROM company_feature_rollouts WHERE company_id='retention-upgrade-company'").first('n')).toBe(0);
 }finally{await rm(temporary,{recursive:true,force:true});}
});
