import {afterEach,beforeAll,beforeEach,expect,it,vi} from 'vitest';
import {applyMigrations,env} from '../../support/runtime-env';
import {expenseDb as db,expenseFixture,fixtureNativeContext,fixtureNativeHttp,key} from '../../support/helpers/expense-fixture';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {attachmentBindingState,enableAttachmentV2ForTest,seedAttachmentSet} from '../../support/helpers/attachment-v2';
import {projectSchema,taskSchema} from '@erpx/operations-server/public/staff-tasks';
import {saveTask} from '../../support/operations/staff-tasks-fixture';
import {getTask} from '@erpx/operations-server/public/staff-task-read';
import {seedRoutineFor,seedRoutineRunTask} from './routine-fixtures';
import {createAttachmentSet,reserveAttachmentFile,listAttachmentSets,attachmentContent} from '@erpx/files-server/public/attachments/service';
import {withdrawSeededAttachment} from '../../support/helpers/attachment-v2';
import {workTaskAttachmentFailure} from '@erpx/operations-server/public/task-attachment-purchases';
import {packageGrantStore,readCompanyPackageGrants,packageGrantRevision} from '@erpx/commercial-server/public/package-grants';
import {withOwnerPackageObligations,ownerPackageObligations} from '@erpx/commercial-server/public/owner-package-obligations';
import type {FileStore} from '@erpx/platform-runtime-server/public/runtime/types';
import {seedProjectFor} from '../projects/project-actual-fixtures';

vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:env.H001_DB,files:env.H001_FILES}),runtimeEnv:async()=>env}));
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
let f:Awaited<ReturnType<typeof expenseFixture>>;
beforeAll(async()=>applyMigrations(db,env.STAFF_TEST_MIGRATIONS));
beforeEach(async()=>{enableAttachmentV2ForTest();f=await expenseFixture();});
afterEach(()=>vi.unstubAllEnvs());
async function purchased(packageId='work',state:'active'|'draining'='active',endsAt:number|null=null){
 const old=(await readCompanyPackageGrants(db,f.company)).find(row=>row.packageId===packageId);
 return packageGrantStore(db,{authorize:async()=>({userId:'isolated-Work-Files-provider'}),obligations:async()=>{throw Error('WORK_FILE_FIXTURE_CANNOT_INACTIVATE');}}).apply({expectedVersion:old?.version??0,idempotencyKey:key(),grant:{companyId:f.company,packageId,packageVersion:1,state,startsAt:0,endsAt,version:(old?.version??0)+1,reason:'Actual original Work evidence fixture purchase',evidence:'test:work-task-files'}});
}
const input=(id:string,version:number,state='ready')=>({targetType:'staff_task',targetId:id,componentKind:'action' as const,componentRef:`task:${state}`,purposeKey:'task_evidence',expectedTargetVersion:version});
async function ordinary(){return String((await saveTask(db,f.claimant,null,taskSchema.parse({title:'Original ordinary Work with private evidence',assigneeUserId:f.head.userId,startApprovers:[],completionApprovers:[]}),key())).id);}
async function bindTaskEvidence(id:string,setId:string,action:'save-progress'|'complete',command:string,version:number){
 const now=Date.now();await db.batch([
  db.prepare("UPDATE attachment_sets SET state='bound',bound_at=?,bound_command_id=?,updated_at=? WHERE id=?").bind(now,command,now,setId),
  db.prepare("UPDATE attachment_links SET state='bound',bound_at=?,binding_type='task_action',binding_id=? WHERE set_id=?").bind(now,`${id}:${action}:${version}`,setId),
  db.prepare("INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES(?,?,?,?,'set.bound',?,?)").bind(`test-attachment-bind-${setId}-${command}`,f.company,setId,f.head.userId,JSON.stringify({bindingType:'task_action',bindingId:`${id}:${action}:${version}`}),now),
 ]);
}
async function act(id:string,action:'start'|'save-progress'|'complete',attachmentSetIds:string[]=[],command=key()){
 const task=await getTask(db,f.head,id),version=task.version+1,state=action==='complete'?'completed':'in_progress',now=Date.now();
 for(const setId of attachmentSetIds)await bindTaskEvidence(id,setId,action as 'save-progress'|'complete',command,version);
 await db.prepare("UPDATE staff_tasks SET state=?,completion_note=CASE WHEN ? IN ('complete','save-progress') THEN ? ELSE completion_note END,blocked_reason=NULL,version=version+1,updated_at=? WHERE id=? AND version=?")
  .bind(state,action,'Actual retained work and evidence',now,id,task.version).run();
 if(action==='complete')await db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?)").bind(`fixture-${key()}`,'task.complete',f.head.userId,'f'.repeat(64),id,JSON.stringify({id,state,version}),now,JSON.stringify({companyId:f.company})).run();
 return {id,state,version,command};
}
async function inactivate(){
 const grants=await readCompanyPackageGrants(db,f.company),current=grants.find(row=>row.packageId==='work')!,scope={companyId:f.company,packageId:'work',packageVersion:1},store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-Work-Files-provider'}),obligations:(tx,companyId,packageId)=>ownerPackageObligations(db,tx,companyId,packageId)}),request={companyId:f.company,expectedRevision:packageGrantRevision(f.company,grants),idempotencyKey:key(),changes:[{expectedVersion:current.version,grant:{...current,state:'inactive' as const,version:current.version+1,reason:'Original task is complete, preserve private evidence history',evidence:'test:work-file-normal-inactive'}}]};
 const preview=await withOwnerPackageObligations(db,scope,tx=>store.batch.previewIn(tx,request));expect(await withOwnerPackageObligations(db,scope,tx=>store.batch.applyIn(tx,request,async()=>{}))).toEqual(preview);
}
it('keeps actual ordinary task evidence through active draining and normal inactive without buying People or Projects',async()=>{
 const id=await ordinary();await seedAttachmentSet(db,f.head,input(id,1));vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');expect(f.head.modules).toEqual([]);
 await expect(listAttachmentSets(db,f.head,{targetType:'staff_task',targetId:id})).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});await expect(createAttachmentSet(db,f.head,input(id,1),key())).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});
 await purchased();await purchased('work','draining');await act(id,'start');
 const files=await seedAttachmentSet(db,f.head,input(id,2,'in_progress')),objectKey=String(await db.prepare('SELECT object_key FROM attachments WHERE id=?').bind(files.sourceId).first('object_key')),bytes='%PDF-1.7 original Work evidence';await env.H001_FILES.put(objectKey,bytes,{httpMetadata:{contentType:'application/pdf'}});await db.prepare('UPDATE attachments SET legal_hold=1 WHERE id=?').bind(files.sourceId).run();
 await act(id,'save-progress',[files.setId]);expect(await attachmentBindingState(db,files.setId)).toMatchObject({set_state:'bound',link_state:'bound'});await act(id,'complete');
 const deliveries=(await db.prepare("SELECT id,user_id FROM staff_notifications WHERE company_id=? AND record_type='task' AND record_id=? AND read_at IS NULL").bind(f.company,id).all<{id:string;user_id:string}>()).results;for(const delivery of deliveries){const recipient=[f.claimant,f.head,f.manager,f.owner].find(actor=>actor.userId===delivery.user_id);if(!recipient)throw Error('ORIGINAL_WORK_FILE_NOTICE_RECIPIENT_REQUIRED');await changeInboxStateNative(recipient,delivery.id,{read:true});}await inactivate();
 expect(await (await attachmentContent(db,env.H001_FILES,f.head,files.linkId,'original')).object.text()).toBe(bytes);expect(await db.prepare('SELECT legal_hold,revoked_at FROM attachments WHERE id=?').bind(files.sourceId).first()).toEqual({legal_hold:1,revoked_at:null});expect((await readCompanyPackageGrants(db,f.company)).map(row=>[row.packageId,row.state])).toEqual([['work','inactive']]);
 await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(f.head.assignmentId).run();await expect(attachmentContent(db,env.H001_FILES,f.head,files.linkId,'original')).rejects.toMatchObject({status:404});
});
it('uses actual routine task identity for its evidence addon and keeps active-only draft intake separate from existing settlement',async()=>{
 const {template}=await seedRoutineFor(db,f.claimant,{title:'Original recurring Work evidence',assigneeUserId:f.head.userId,startApprovers:[],completionApprovers:[f.manager.userId]}),run=await seedRoutineRunTask(db,{templateId:template.id,companyId:f.claimant.companyId,creatorUserId:f.claimant.userId,key:key(),dueAt:Date.now()+86_400_000}),id=String(run.id);const retained=await seedAttachmentSet(db,f.head,input(id,1));vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');await purchased();
 await expect(listAttachmentSets(db,f.head,{targetType:'staff_task',targetId:id})).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});await purchased('work-routines');expect((await listAttachmentSets(db,f.head,{targetType:'staff_task',targetId:id})).map(row=>row.id)).toEqual([retained.setId]);await purchased('work-routines','draining');await act(id,'start');const files=await seedAttachmentSet(db,f.head,input(id,2,'in_progress'));await act(id,'save-progress',[files.setId]);expect(await attachmentBindingState(db,files.setId)).toMatchObject({set_state:'bound',link_state:'bound'});
 const draft=await saveTask(db,f.claimant,null,taskSchema.parse({title:'Original unsent Work draft',dueAt:new Date(Date.now()+86_400_000).toISOString(),assigneeUserId:f.head.userId,startApprovers:[],completionApprovers:[f.manager.userId]}),key()),draftId=String(draft.id);await purchased('work','draining');await expect(createAttachmentSet(db,f.claimant,input(draftId,1,'draft'),key())).rejects.toMatchObject({code:'PACKAGE_DRAINING'});
});
it('rolls back the whole original staged evidence mutation after deferred task source or assignment changes and retries unchanged',async()=>{
 const id=await ordinary();vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');await purchased();const files=await seedAttachmentSet(db,f.head,input(id,1)),command=key();
 for(const kind of ['source','iam'] as const){
  const fault=`work_file_${kind}_${key().replaceAll('-','')}`,effect=kind==='source'?`UPDATE staff_tasks SET title='Unexpected deferred task body' WHERE id='${id}'`:`UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${f.head.assignmentId}'`;
  await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN ${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON attachment_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id='${files.linkId}' AND NEW.action='link.withdrawn') EXECUTE FUNCTION ${fault}()`);
  try{await expect(withdrawSeededAttachment(db,f.head,files.linkId,'Withdraw only the original staged evidence',command,{failure:workTaskAttachmentFailure,after:async database=>{if(kind==='source'){const title=await database.prepare('SELECT title FROM staff_tasks WHERE id=?').bind(id).first<string>('title');if(title!=='Original ordinary Work with private evidence')throw Object.assign(new Error('The deferred Work task source changed.'),{status:409,code:'WORK_TASK_ATTACHMENT_CHANGED'});}else{const assignment=await database.prepare('SELECT revoked_at FROM assignments WHERE id=?').bind(f.head.assignmentId).first<{revoked_at:number|null}>();if(assignment?.revoked_at!==null)throw Object.assign(new Error('The deferred Work assignment changed.'),{status:409,code:'WORK_TASK_ATTACHMENT_CHANGED'});}}})).rejects.toMatchObject({code:'WORK_TASK_ATTACHMENT_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${fault} ON attachment_events;DROP FUNCTION ${fault}()`);}
  expect(await attachmentBindingState(db,files.setId)).toMatchObject({set_state:'draft',link_state:'draft'});expect((await getTask(db,f.head,id)).title).toBe('Original ordinary Work with private evidence');expect(await db.prepare('SELECT revoked_at,version FROM assignments WHERE id=?').bind(f.head.assignmentId).first()).toEqual({revoked_at:null,version:1});
 }
 expect(await withdrawSeededAttachment(db,f.head,files.linkId,'Withdraw only the original staged evidence',command,{failure:workTaskAttachmentFailure})).toMatchObject({state:'withdrawn'});
});
it('refuses an arbitrary supplied transaction for ordinary Work evidence while the normal complete Files owner still succeeds',async()=>{
 const id=await ordinary();vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');await purchased();const files=await seedAttachmentSet(db,f.head,input(id,1));
 await expect(db.transaction(async tx=>{await tx.prepare('SELECT 1').first();return withdrawSeededAttachment(tx,f.head,files.linkId,'Original source leases cannot be claimed after a snapshot',key(),{requireOwnedUnit:'WORK_TASK_FILE_TRANSACTION_REQUIRED'});})).rejects.toMatchObject({code:'WORK_TASK_FILE_TRANSACTION_REQUIRED'});expect(await attachmentBindingState(db,files.setId)).toMatchObject({link_state:'draft'});await withdrawSeededAttachment(db,f.head,files.linkId,'Normal owned original Files transaction',key());expect(await attachmentBindingState(db,files.setId)).toMatchObject({link_state:'withdrawn'});
});

it('keeps actual Projects-only task evidence on its original foundation under both enforced gates without a Work or People grant',async()=>{
 await purchased('projects');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_PROJECTS_PACKAGE_ENFORCEMENT','enforced');const project=await seedProjectFor(db,f.owner,null,projectSchema.parse({title:'Actual independently purchased Project',memberUserIds:[f.head.userId]}),key()),task=await saveTask(db,f.owner,null,taskSchema.parse({title:'Actual included Project work',assigneeUserId:f.head.userId,projectId:String(project.id),startApprovers:[],completionApprovers:[]}),key()),id=String(task.id);await act(id,'start');const files=await seedAttachmentSet(db,f.head,input(id,2,'in_progress'));await act(id,'save-progress',[files.setId]);expect(await attachmentBindingState(db,files.setId)).toMatchObject({set_state:'bound',link_state:'bound'});expect((await readCompanyPackageGrants(db,f.company)).map(row=>row.packageId)).toEqual(['projects']);
});
it('repeats the actual active-only draft File clock after deferred effects and retains the exact key for normal renewal retry',async()=>{
 const draft=await saveTask(db,f.claimant,null,taskSchema.parse({title:'Original reviewed draft before purchase',assigneeUserId:f.head.userId,completionApprovers:[f.manager.userId],dueAt:new Date(Date.now()+86_400_000).toISOString()}),key()),id=String(draft.id);vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');await purchased('work','active',Date.now()+2500);const payload=input(id,1,'draft'),command=key(),fault=`work_file_expiry_${key().replaceAll('-','')}`;
 await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(2.65);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON attachment_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.action='set.created' AND NEW.company_id='${f.company}') EXECUTE FUNCTION ${fault}()`);
 try{await expect(createAttachmentSet(db,f.claimant,payload,command)).rejects.toMatchObject({code:'PACKAGE_CAPABILITY_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${fault} ON attachment_events;DROP FUNCTION ${fault}()`);}expect(await db.prepare("SELECT id FROM attachment_sets WHERE target_type='staff_task' AND target_id=?").bind(id).first()).toBeNull();expect((await getTask(db,f.claimant,id)).version).toBe(1);await purchased();const saved=await createAttachmentSet(db,f.claimant,payload,command);expect(await createAttachmentSet(db,f.claimant,payload,command)).toEqual(saved);
});

it('consumes private task bytes before its deferred access audit and rejects late source or current IAM changes without exposing a stream',async()=>{
 const id=await ordinary();await purchased();vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');expect(f.head.modules).toEqual([]);await act(id,'start');
 const evidence=await seedAttachmentSet(db,f.head,input(id,2,'in_progress')),objectKey=String(await db.prepare('SELECT object_key FROM attachments WHERE id=?').bind(evidence.sourceId).first('object_key')),bytes='%PDF-1.7 exact private Work read race';await env.H001_FILES.put(objectKey,bytes);await act(id,'save-progress',[evidence.setId]);await db.prepare('UPDATE attachments SET legal_hold=1 WHERE id=?').bind(evidence.sourceId).run();
 let consumed=0;const files:FileStore={put:(...args)=>env.H001_FILES.put(...args),head:(...args)=>env.H001_FILES.head(...args),delete:(...args)=>env.H001_FILES.delete(...args),list:(...args)=>env.H001_FILES.list(...args),get:async(...args)=>{const object=await env.H001_FILES.get(...args);return object?{...object,arrayBuffer:async()=>{consumed++;return object.arrayBuffer();}}:null;}};
 const baseline=Number(await db.prepare("SELECT count(*) n FROM attachment_access_events WHERE link_id=? AND outcome='allowed'").bind(evidence.linkId).first('n'));
 for(const kind of ['source','iam'] as const){
  const fault=`work_read_${kind}_${key().replaceAll('-','')}`,effect=kind==='source'?`UPDATE staff_tasks SET title='Late private-read source body' WHERE id='${id}'`:`UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${f.head.assignmentId}'`;
  await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN ${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id='${evidence.linkId}' AND NEW.outcome='allowed' AND NEW.variant='original') EXECUTE FUNCTION ${fault}()`);
  try{await expect(attachmentContent(db,files,f.head,evidence.linkId,'original')).rejects.toMatchObject({code:'WORK_TASK_FILE_READ_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${fault} ON attachment_access_events;DROP FUNCTION ${fault}()`);}
  expect(Number(await db.prepare("SELECT count(*) n FROM attachment_access_events WHERE link_id=? AND outcome='allowed'").bind(evidence.linkId).first('n'))).toBe(baseline);
  expect((await getTask(db,f.head,id)).title).toBe('Original ordinary Work with private evidence');expect(await db.prepare('SELECT revoked_at,version FROM assignments WHERE id=?').bind(f.head.assignmentId).first()).toEqual({revoked_at:null,version:1});
 }
 expect(consumed).toBe(2);const result=await attachmentContent(db,files,f.head,evidence.linkId,'original');expect(consumed).toBe(3);expect(await result.object.text()).toBe(bytes);expect(await new Response(result.object.body).text()).toBe(bytes);expect(await db.prepare('SELECT legal_hold,revoked_at FROM attachments WHERE id=?').bind(evidence.sourceId).first()).toEqual({legal_hold:1,revoked_at:null});
 await expect(db.transaction(async tx=>{await tx.prepare('SELECT 1').first();return attachmentContent(tx,files,f.head,evidence.linkId,'original');})).rejects.toMatchObject({code:'WORK_TASK_FILE_READ_TRANSACTION_REQUIRED'});expect(consumed).toBe(3);
});

it('keeps the original reviewer read policy distinct from evidence writers and buffers actual Projects-only retained private bytes',async()=>{
 await purchased('projects');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_PROJECTS_PACKAGE_ENFORCEMENT','enforced');
 const project=await seedProjectFor(db,f.owner,null,projectSchema.parse({title:'Private Project read source',memberUserIds:[f.head.userId]}),key()),task=await saveTask(db,f.owner,null,taskSchema.parse({title:'Project read policy proof',assigneeUserId:f.head.userId,projectId:String(project.id),startApprovers:[],completionApprovers:[]}),key()),id=String(task.id);await act(id,'start');const evidence=await seedAttachmentSet(db,f.head,input(id,2,'in_progress')),objectKey=String(await db.prepare('SELECT object_key FROM attachments WHERE id=?').bind(evidence.sourceId).first('object_key')),bytes='%PDF-1.7 included Project task foundation';await env.H001_FILES.put(objectKey,bytes);await act(id,'save-progress',[evidence.setId]);await db.prepare('UPDATE attachments SET legal_hold=1 WHERE id=?').bind(evidence.sourceId).run();await purchased('projects','draining');
 expect(await (await attachmentContent(db,env.H001_FILES,f.owner,evidence.linkId,'original')).object.text()).toBe(bytes);expect((await readCompanyPackageGrants(db,f.company)).map(row=>row.packageId)).toEqual(['projects']);expect(f.head.modules).toEqual([]);
 const fault=`project_read_${key().replaceAll('-','')}`;await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE staff_projects SET title='Late Project read source' WHERE id='${project.id}';RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id='${evidence.linkId}' AND NEW.outcome='allowed') EXECUTE FUNCTION ${fault}()`);
 try{await expect(attachmentContent(db,env.H001_FILES,f.head,evidence.linkId,'original')).rejects.toMatchObject({code:'WORK_TASK_FILE_READ_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${fault} ON attachment_access_events;DROP FUNCTION ${fault}()`);}
 expect(await (await attachmentContent(db,env.H001_FILES,f.head,evidence.linkId,'original')).object.text()).toBe(bytes);expect(await db.prepare('SELECT title FROM staff_projects WHERE id=?').bind(project.id).first('title')).toBe('Private Project read source');
});

it('reads separate Company task bytes through deferred source assertions without hidden lease-upgrade deadlock retries',async()=>{
 const {measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),other=await expenseFixture(),id=await ordinary(),otherTask=await saveTask(db,other.claimant,null,taskSchema.parse({title:'Separate Company private evidence',assigneeUserId:other.head.userId,startApprovers:[],completionApprovers:[]}),key());
 await purchased();await packageGrantStore(db,{authorize:async()=>({userId:'isolated-Work-Files-provider'}),obligations:async()=>{throw Error('WORK_READ_CANNOT_INACTIVATE');}}).apply({expectedVersion:0,idempotencyKey:key(),grant:{companyId:other.company,packageId:'work',packageVersion:1,state:'active',startsAt:0,endsAt:null,version:1,reason:'Independent actual Company Work fixture',evidence:'test:work-byte-companies'}});
 const first=await seedAttachmentSet(db,f.head,input(id,1)),second=await seedAttachmentSet(db,other.head,input(String(otherTask.id),1)),cases=[{fixture:f,id,file:first,bytes:'%PDF-1.7 first Company exact task'},{fixture:other,id:String(otherTask.id),file:second,bytes:'%PDF-1.7 separate Company exact task'}];
 for(const item of cases){const objectKey=String(await db.prepare('SELECT object_key FROM attachments WHERE id=?').bind(item.file.sourceId).first('object_key'));await env.H001_FILES.put(objectKey,item.bytes);}
 vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');const fault=`work_read_parallel_${key().replaceAll('-','')}`;
 // Both normal reads perform their real audit INSERT. A deferred source
 // assertion needs a writer lease even when it verifies the unchanged value.
 // The adapter's automatic retry must not conceal a table-lock upgrade cycle.
 await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(0.12);UPDATE staff_tasks SET title=title WHERE id=CASE WHEN NEW.link_id='${first.linkId}' THEN '${id}' ELSE '${otherTask.id}' END;RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id IN ('${first.linkId}','${second.linkId}') AND NEW.outcome='allowed') EXECUTE FUNCTION ${fault}()`);
 try{const measured=await measureReads(()=>Promise.all(cases.map(item=>attachmentContent(db,env.H001_FILES,item.fixture.head,item.file.linkId,'original'))));expect(measured.result).toHaveLength(2);expect(measured.metrics.deadlockFailures??0).toBe(0);for(let i=0;i<cases.length;i++)expect(await measured.result[i].object.text()).toBe(cases[i].bytes);}
 finally{await db.exec(`DROP TRIGGER ${fault} ON attachment_access_events;DROP FUNCTION ${fault}()`);}
 for(const item of cases){expect(await db.prepare('SELECT company_id,title,version FROM staff_tasks WHERE id=?').bind(item.id).first()).toEqual({company_id:item.fixture.company,title:item.fixture===f?'Original ordinary Work with private evidence':'Separate Company private evidence',version:1});expect(Number(await db.prepare("SELECT count(*) n FROM attachment_access_events WHERE link_id=? AND company_id=? AND actor_id=? AND outcome='allowed'").bind(item.file.linkId,item.fixture.company,item.fixture.head.userId).first('n'))).toBe(1);}
});

it('protects normal legacy employee reads with enforcement disabled and leases the real pending-upload task link before a source exists',async()=>{
 vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','disabled');vi.stubEnv('ERPX_PROJECTS_PACKAGE_ENFORCEMENT','disabled');const id=await ordinary(),set=await createAttachmentSet(db,f.head,input(id,1),key()),reserved=await reserveAttachmentFile(db,f.head,set.id,{filename:'pending-private-task.png',mediaType:'image/png',bytes:32},key());
 expect(await db.prepare('SELECT attachment_id FROM attachment_links WHERE id=?').bind(reserved.attachmentLinkId).first('attachment_id')).toBeNull();
 await expect(db.transaction(async tx=>{await tx.prepare('SELECT 1').first();return attachmentContent(tx,env.H001_FILES,f.head,reserved.attachmentLinkId,'original');})).rejects.toMatchObject({code:'WORK_TASK_FILE_READ_TRANSACTION_REQUIRED'});
 await expect(attachmentContent(db,env.H001_FILES,f.head,reserved.attachmentLinkId,'original')).rejects.toMatchObject({code:'ATTACHMENT_LINK_NOT_FOUND'});
 const evidence=await seedAttachmentSet(db,f.head,input(id,1,'separate-readable-evidence')),objectKey=String(await db.prepare('SELECT object_key FROM attachments WHERE id=?').bind(evidence.sourceId).first('object_key')),bytes='%PDF-1.7 original module-empty employee source';await env.H001_FILES.put(objectKey,bytes);expect(f.head.modules).toEqual([]);expect(await readCompanyPackageGrants(db,f.company)).toEqual([]);
 const fault=`work_read_legacy_${key().replaceAll('-','')}`;await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${f.head.assignmentId}';RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id='${evidence.linkId}' AND NEW.outcome='allowed') EXECUTE FUNCTION ${fault}()`);
 try{await expect(attachmentContent(db,env.H001_FILES,f.head,evidence.linkId,'original')).rejects.toMatchObject({code:'WORK_TASK_FILE_READ_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${fault} ON attachment_access_events;DROP FUNCTION ${fault}()`);}
 expect(await db.prepare('SELECT revoked_at,version FROM assignments WHERE id=?').bind(f.head.assignmentId).first()).toEqual({revoked_at:null,version:1});expect(await (await attachmentContent(db,env.H001_FILES,f.head,evidence.linkId,'original')).object.text()).toBe(bytes);
});

it.each(['disabled','enforced'] as const)('retains the original denied Task read audit only after current source checks and releases no bytes (%s)',async mode=>{
 const id=await ordinary(),evidence=await seedAttachmentSet(db,f.head,input(id,1));
 await purchased();vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT',mode);
 let gets=0;const files:FileStore={put:(...args)=>env.H001_FILES.put(...args),head:(...args)=>env.H001_FILES.head(...args),delete:(...args)=>env.H001_FILES.delete(...args),list:(...args)=>env.H001_FILES.list(...args),get:async(...args)=>{gets++;return env.H001_FILES.get(...args);}};
 const audits=async()=>Number(await db.prepare("SELECT count(*) n FROM attachment_access_events WHERE link_id=? AND actor_id=? AND outcome='denied'").bind(evidence.linkId,f.manager.userId).first('n'));
 expect(await audits()).toBe(0);
 for(const kind of ['source','iam'] as const){
  const fault=`work_denied_${key().replaceAll('-','')}`,effect=kind==='source'?`UPDATE staff_tasks SET title='Late denied source' WHERE id='${id}'`:`UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${f.manager.assignmentId}'`;
  await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN ${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id='${evidence.linkId}' AND NEW.outcome='denied') EXECUTE FUNCTION ${fault}()`);
  try{await expect(attachmentContent(db,files,f.manager,evidence.linkId,'original')).rejects.toMatchObject({code:'WORK_TASK_FILE_READ_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${fault} ON attachment_access_events;DROP FUNCTION ${fault}()`);}
  expect(await audits()).toBe(0);expect(await db.prepare('SELECT title FROM staff_tasks WHERE id=?').bind(id).first<string>('title')).toBe('Original ordinary Work with private evidence');
  expect(await db.prepare('SELECT revoked_at,version FROM assignments WHERE id=?').bind(f.manager.assignmentId).first()).toEqual({revoked_at:null,version:1});
 }
 await expect(attachmentContent(db,files,f.manager,evidence.linkId,'original')).rejects.toMatchObject({status:404});expect(await audits()).toBe(1);expect(gets).toBe(0);
 await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(f.manager.assignmentId).run();
 await expect(attachmentContent(db,files,f.manager,evidence.linkId,'original')).rejects.toMatchObject({status:404});expect(await audits()).toBe(2);expect(gets).toBe(0);
 const invalidFault=`work_already_denied_${key().replaceAll('-','')}`;
 await db.exec(`CREATE FUNCTION ${invalidFault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE assignments SET version=version+1 WHERE id='${f.manager.assignmentId}';RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${invalidFault} AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id='${evidence.linkId}' AND NEW.outcome='denied') EXECUTE FUNCTION ${invalidFault}()`);
 try{await expect(attachmentContent(db,files,f.manager,evidence.linkId,'original')).rejects.toMatchObject({code:'WORK_TASK_FILE_READ_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${invalidFault} ON attachment_access_events;DROP FUNCTION ${invalidFault}()`);}
 expect(await audits()).toBe(2);expect(await db.prepare('SELECT revoked_at,version FROM assignments WHERE id=?').bind(f.manager.assignmentId).first()).toEqual({revoked_at:1,version:2});
 expect(Number(await db.prepare("SELECT count(*) n FROM attachment_access_events WHERE link_id=? AND actor_id=? AND outcome='allowed'").bind(evidence.linkId,f.manager.userId).first('n'))).toBe(0);
});

it.each(['disabled','enforced'] as const)('retains actual quarantine and missing-byte Task denials only while the original source is unchanged (%s)',async mode=>{
 const id=await ordinary();await purchased();vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT',mode);
 for(const unavailable of [{state:'quarantined',status:423,code:'ATTACHMENT_NOT_AVAILABLE'},{state:'available',status:503,code:'FILE_UNAVAILABLE'}] as const){
  const evidence=await seedAttachmentSet(db,f.head,{...input(id,1,`unavailable:${unavailable.state}`),sourceState:unavailable.state}),objectKey=await db.prepare('SELECT object_key FROM attachments WHERE id=?').bind(evidence.sourceId).first<string>('object_key');if(!objectKey)throw Error('ACTUAL_TASK_OBJECT_REQUIRED');await env.H001_FILES.delete(objectKey);
  const count=()=>db.prepare("SELECT count(*)::int n FROM attachment_access_events WHERE link_id=? AND outcome='denied' AND reason=?").bind(evidence.linkId,unavailable.code).first<number>('n'),fault=`work_unavailable_${key().replaceAll('-','')}`;
  await db.exec(`CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE staff_tasks SET title='Late unavailable Task source' WHERE id='${id}';RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id='${evidence.linkId}' AND NEW.outcome='denied') EXECUTE FUNCTION ${fault}()`);
  try{await expect(attachmentContent(db,env.H001_FILES,f.head,evidence.linkId,'original')).rejects.toMatchObject({code:'WORK_TASK_FILE_READ_CHANGED'});}finally{await db.exec(`DROP TRIGGER ${fault} ON attachment_access_events;DROP FUNCTION ${fault}()`);}
  expect(await count()).toBe(0);expect(await db.prepare('SELECT title FROM staff_tasks WHERE id=?').bind(id).first<string>('title')).toBe('Original ordinary Work with private evidence');
  await expect(attachmentContent(db,env.H001_FILES,f.head,evidence.linkId,'original')).rejects.toMatchObject({status:unavailable.status,code:unavailable.code});expect(await count()).toBe(1);
  expect(await db.prepare("SELECT count(*)::int n FROM attachment_access_events WHERE link_id=? AND outcome='allowed'").bind(evidence.linkId).first('n')).toBe(0);
 }
});
