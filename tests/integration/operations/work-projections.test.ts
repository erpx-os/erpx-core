import {afterEach,beforeAll,beforeEach,expect,it,vi} from 'vitest';
import {applyMigrations,env} from '../../support/runtime-env';
import {expenseDb as db,expenseFixture,key} from '../../support/helpers/expense-fixture';
import {projectSchema,taskSchema} from '@erpx/operations-server/public/staff-tasks';
import {saveTask} from '../../support/operations/staff-tasks-fixture';
import {getTask} from '@erpx/operations-server/public/staff-task-read';
import {seedRoutineFor,seedRoutineRunTask,seedRoutineTemplate} from './routine-fixtures';
import {getRecordTitle as nativeGetRecordTitle,searchReferences as nativeSearchReferences} from '@erpx/records-server/public/native-records-detail';
import {recordsPage as nativeRecordsPage} from '@erpx/records-server/public/native-records-registry';
import {publishRecordsConfig,richRecordsActor} from '../../support/helpers/native-records-plumbing';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
async function getRecordTitle(actor:WorkContext,moduleId:string,id:string,_cookie?:string|null){publishRecordsConfig(actor);const rich=await richRecordsActor(actor);return nativeGetRecordTitle(rich.actor,moduleId,id,rich.cookie);}
async function searchReferences(actor:WorkContext,query:string,_cookie?:string|null){if(!query)return nativeSearchReferences(actor,query,null);publishRecordsConfig(actor);const rich=await richRecordsActor(actor);return nativeSearchReferences(rich.actor,query,rich.cookie);}
async function recordsPage(actor:WorkContext,moduleId:string,sectionId:string,query:Readonly<{q?:string;cursor?:string}>,_cookie?:string|null){publishRecordsConfig(actor);const rich=await richRecordsActor(actor);return nativeRecordsPage(rich.actor,moduleId,sectionId,query,rich.cookie);}
import {inboxPageNative} from '../../support/helpers/inbox-fixture';
import {listStaffNotifications,notificationsPage} from '@erpx/collaboration-server/public/staff-notifications';
import {packageGrantStore,readCompanyPackageGrants} from '@erpx/commercial-server/public/package-grants';
import {readExecutiveMetricProjection} from '@erpx/operations-server/public/executive-metric-projections';
import {metricCatalogFor,queryMetric} from '@erpx/platform-runtime-server/public/executive/metrics';
import {searchExecutiveEvidence,readExecutiveEvidence} from '@erpx/platform-runtime-server/public/executive/evidence';
import {seedProjectFor} from '../projects/project-actual-fixtures';
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:env.H001_DB,files:env.H001_FILES}),runtimeEnv:async()=>env}));
let f:Awaited<ReturnType<typeof expenseFixture>>;
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);await applyMigrations(env.CONTROL_DB,env.CONTROL_TEST_MIGRATIONS);});
beforeEach(async()=>{f=await expenseFixture();f.head.modules=['operations','collaboration','projects'];});
afterEach(()=>vi.unstubAllEnvs());
async function purchase(packageId='work',state:'active'|'draining'='active'){
 const old=(await readCompanyPackageGrants(db,f.company)).find(row=>row.packageId===packageId);
 return packageGrantStore(db,{authorize:async()=>({userId:'isolated-Work-projection-provider'}),obligations:async()=>{throw Error('WORK_PROJECTION_FIXTURE_CANNOT_INACTIVATE');}}).apply({expectedVersion:old?.version??0,idempotencyKey:key(),grant:{companyId:f.company,packageId,packageVersion:1,state,startsAt:0,endsAt:null,version:(old?.version??0)+1,reason:'Original Work source projection fixture',evidence:'test:work-projections'}});
}
const filters=()=>({from:new Date(Date.now()-86400000).toISOString().slice(0,10),to:new Date().toISOString().slice(0,10),currency:'THB'});
type SeedInboxEventInput={key:string,companyId:string,sourceType:string,sourceId:string,sourceVersion:number,actorUserId?:string|null,category:string,preview:string,recipientIds:string[],createdAt?:number};
// Direct native seeding with the owner literals pinned in
// modules/collaboration/server/src/adapters/inbox_write.rs
// (INSERT_EVENT_SQL / INSERT_DELIVERY_SQL), replacing the retired TS
// writer calls in this suite.
async function seedInboxEvent(database:typeof db,input:SeedInboxEventInput){
 const now=input.createdAt??Date.now();
 await database.prepare("INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(company_id,event_key) DO NOTHING").bind(key(),input.companyId,input.key,input.sourceType,input.sourceId,input.sourceVersion,input.actorUserId??null,input.category,input.preview,now).run();
 const eventId=await database.prepare("SELECT id FROM inbox_events WHERE company_id=? AND event_key=?").bind(input.companyId,input.key).first<string>("id")??"";
 for(const userId of new Set(input.recipientIds))await database.prepare("INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES(?,?,?,?,?) ON CONFLICT(event_id,user_id) DO NOTHING").bind(key(),eventId,input.companyId,userId,now).run();
}
async function task(assignee=f.head,projectId?:string){return String((await saveTask(db,f.claimant,null,taskSchema.parse({title:'Original Work projection source',assigneeUserId:assignee.userId,projectId,startApprovers:[],completionApprovers:[]}),key())).id);}
async function record(id:string,index=0,actor=f.claimant){const row=await getTask(db,actor,id),now=Date.now()+index;await db.prepare("INSERT INTO workspace_records(module_id,id,section_id,title,description,status,fields_json,company_id,branch_id,department_id,created_by,updated_by,created_at,updated_at) VALUES('operations',?,'exceptions','Work projection source','','draft','[]',?,?,?,?,?,?,?)").bind(id,f.company,row.branch_id,row.department_id,f.claimant.userId,f.claimant.userId,now,now).run();}
it('applies actual ordinary Task history and participant policy before Records search and both notification limits, then rejects stale selected context',async()=>{
 const valid=await task(),privateTask=await task(f.tie);await record(valid);await record(privateTask,1);
 const now=Date.now();
 for(let index=0;index<106;index++){
  const id=index===0?valid:index%2?privateTask:key(),message=index===0?'Actual retained Work task':'Private or missing Work task cannot consume the cursor';
  await db.prepare("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,'task',?,?,?,?)").bind(key(),f.company,f.head.userId,id,index+100,message,now+index).run();
  await seedInboxEvent(db,{key:key(),companyId:f.company,sourceType:'task',sourceId:id,sourceVersion:1,category:'work',preview:message,recipientIds:[f.head.userId]});
 }
 vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');expect(f.head.modules).toEqual(['operations','collaboration','projects']);
 expect((await recordsPage(f.head,'operations','exceptions',{},null)).items).toEqual([]);expect((await searchReferences(f.head,'Work projection source',null)).flatMap(row=>'id' in row?[row.id]:[])).toEqual([]);expect((await listStaffNotifications(db,f.head)).filter(row=>row.record_type==='task')).toEqual([]);expect((await inboxPageNative(f.head,{view:'all'})).items.filter(row=>row.sourceType==='task')).toEqual([]);await expect(getRecordTitle(f.head,'operations',valid,null)).rejects.toMatchObject({status:404});
 await purchase();await purchase('work','draining');
 expect((await recordsPage(f.head,'operations','exceptions',{},null)).items.map(row=>row.id)).toEqual([valid]);expect((await searchReferences(f.head,'Work projection source',null)).flatMap(row=>'id' in row?[row.id]:[])).toEqual([valid]);expect(await getRecordTitle(f.head,'operations',valid,null)).toEqual(expect.any(String));await expect(getRecordTitle(f.head,'operations',privateTask,null)).rejects.toMatchObject({status:404});
 const notices=await listStaffNotifications(db,f.head);expect(notices.some(row=>row.record_id===valid)).toBe(true);expect(notices.some(row=>row.message.startsWith('Private or missing'))).toBe(false);expect((await notificationsPage(db,f.head,{view:'all'})).items.some(row=>row.record_id===valid)).toBe(true);const inbox=await inboxPageNative(f.head,{view:'all'});expect(inbox.items.some(row=>row.sourceId===valid)).toBe(true);expect(inbox.items.some(row=>row.message.startsWith('Private or missing'))).toBe(false);
 const version=Number(await db.prepare('SELECT version FROM assignments WHERE id=?').bind(f.head.assignmentId).first('version')),session=key();await db.prepare('INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,revision,assignment_version,updated_at,expires_at) VALUES(?,?,?,?,1,?,?,?)').bind(session,f.head.userId,f.company,f.head.assignmentId,version,Date.now(),Date.now()+60000).run();const captured={...f.head,authority:{sessionId:session,revision:1,assignmentVersion:version}};
 expect((await listStaffNotifications(db,captured)).some(row=>row.record_id===valid)).toBe(true);await db.prepare('UPDATE active_work_contexts SET revision=revision+1 WHERE session_id=?').bind(session).run();expect((await listStaffNotifications(db,captured)).filter(row=>row.record_type==='task')).toEqual([]);expect((await inboxPageNative(captured,{view:'all'})).items.filter(row=>row.sourceType==='task')).toEqual([]);await expect(getRecordTitle(captured,'operations',valid,null)).rejects.toMatchObject({status:404});
});
it('keeps actual routine addon identity out of generic records until purchased and preserves draining history',async()=>{
 const {template}=await seedRoutineFor(db,f.claimant,{title:'Original routine projection',assigneeUserId:f.head.userId,startApprovers:[],completionApprovers:[f.manager.userId]}),run=await seedRoutineRunTask(db,{templateId:template.id,companyId:f.claimant.companyId,creatorUserId:f.claimant.userId,key:key(),dueAt:Date.now()+60000}),id=String(run.id);await record(id);vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');await purchase();
 expect((await recordsPage(f.head,'operations','exceptions',{},null)).items).toEqual([]);await expect(getRecordTitle(f.head,'operations',id,null)).rejects.toMatchObject({status:404});await purchase('work-routines');await purchase('work-routines','draining');await purchase('work','draining');expect((await recordsPage(f.head,'operations','exceptions',{},null)).items.map(row=>row.id)).toEqual([id]);expect(await getRecordTitle(f.head,'operations',id,null)).toEqual(expect.any(String));
});
it('keeps Projects-only Task metric and evidence foundations without Work or People and rechecks captured drilldown after original IAM revocation',async()=>{
 const project=await seedProjectFor(db,f.claimant,null,projectSchema.parse({title:'Original Projects-only metric foundation',memberUserIds:[f.head.userId]}),key()),id=await task(f.head,String(project.id));await record(id);await purchase('projects');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_PROJECTS_PACKAGE_ENFORCEMENT','enforced');
 const day=Date.now()-60000;await db.prepare('UPDATE staff_tasks SET due_at=? WHERE id=?').bind(day,id).run();
 expect((await recordsPage(f.head,'operations','exceptions',{},null)).items.map(row=>row.id)).toEqual([id]);expect((await metricCatalogFor(db,f.head)).find(row=>row.id==='my-tasks')?.available).toBe(true);const projection=await readExecutiveMetricProjection(db,f.head,'my-tasks',filters(),'default');expect(projection.raw).toEqual([{label:'ready',value:'1'}]);expect((await projection.source({label:'ready',page:1},'1')).rows.map(row=>row.id)).toEqual([id]);expect((await readCompanyPackageGrants(db,f.company)).map(row=>row.packageId)).toEqual(['projects']);
 await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(f.head.assignmentId).run();expect((await metricCatalogFor(db,f.head)).find(row=>row.id==='my-tasks')?.available).toBe(false);await expect(projection.source({label:'ready',page:1},'1')).rejects.toMatchObject({code:'METRIC_SOURCE_UNAVAILABLE'});
});
it('clamps ordinary Work metric rows and evidence to current purchase history and original task participant',async()=>{
 const valid=await task(),privateTask=await task(f.tie),due=Date.now()-60000;await db.prepare('UPDATE staff_tasks SET due_at=? WHERE id IN (?,?)').bind(due,valid,privateTask).run();vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');
 expect((await metricCatalogFor(db,f.head)).find(row=>row.id==='open-operations-exceptions')?.available).toBe(false);await expect(queryMetric(db,f.head,'open-operations-exceptions',filters())).rejects.toMatchObject({code:'METRIC_SOURCE_UNAVAILABLE'});await purchase();await purchase('work','draining');
 expect((await queryMetric(db,f.head,'open-operations-exceptions',filters())).total).toBe('1');expect((await searchExecutiveEvidence(db,f.head,{metric:'open-operations-exceptions',filters:filters(),limit:1})).items.map(row=>row.href)).toEqual([`/staff-tasks/${valid}`]);await expect(readExecutiveEvidence(db,f.head,'open-operations-exceptions',Buffer.from(JSON.stringify({metric:'open-operations-exceptions',id:privateTask})).toString('base64url'),filters())).rejects.toMatchObject({status:404});
 const projection=await readExecutiveMetricProjection(db,f.head,'open-operations-exceptions',filters(),'default');await db.prepare('UPDATE staff_tasks SET assignee_user_id=? WHERE id=?').bind(f.tie.userId,valid).run();expect((await projection.source({label:'Overdue operational tasks',page:1},'1')).rows).toEqual([]);
});

it('rechecks a captured Work task item and removes unavailable draft actions while retaining existing cancellation policy',async()=>{
 const {getStaffWork}=await import('@erpx/work-projection-server/adapters/domain-work'),{enrichFlowWork}=await import('@erpx/workflow-server/public/flow-work');
 const created=await saveTask(db,f.claimant,null,taskSchema.parse({title:'Original reviewed Work draft',assigneeUserId:f.head.userId,completionApprovers:[f.manager.userId],dueAt:new Date(Date.now()+86400000).toISOString()}),key()),id=String(created.id),stale=(await getStaffWork(f.claimant)).filter(row=>row.id===id);expect(stale).toHaveLength(1);expect(stale[0].canAct).toBe(true);
 vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');expect((await enrichFlowWork(f.claimant,stale)).filter(row=>row.id===id)).toEqual([]);await purchase();expect((await enrichFlowWork(f.claimant,stale)).find(row=>row.id===id)?.canAct).toBe(true);await purchase('work','draining');expect((await enrichFlowWork(f.claimant,stale)).find(row=>row.id===id)).toMatchObject({canAct:false,queue:'waiting'});
 await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(f.claimant.assignmentId).run();expect((await enrichFlowWork(f.claimant,stale)).filter(row=>row.id===id)).toEqual([]);
});
it('counts only actual licensed ordinary or Project routine templates and retains original unpublished visibility',async()=>{
 const project=await seedProjectFor(db,f.claimant,null,projectSchema.parse({title:'Original Project routine metric',memberUserIds:[f.head.userId]}),key());
 const base={assigneeUserId:f.head.userId,startApprovers:[],completionApprovers:[f.manager.userId]};
 await seedRoutineTemplate(db,{companyId:f.company,branchId:f.claimant.branchId,departmentId:f.claimant.departmentId,creatorUserId:f.claimant.userId,title:'Original ordinary published routine',...base});await seedRoutineTemplate(db,{companyId:f.company,branchId:f.tie.branchId,departmentId:f.tie.departmentId,creatorUserId:f.tie.userId,title:'Original private unpublished routine',published:false,...base});await seedRoutineTemplate(db,{companyId:f.company,branchId:f.claimant.branchId,departmentId:f.claimant.departmentId,creatorUserId:f.claimant.userId,title:'Original Project published routine',projectId:String(project.id),...base});
 await purchase('projects');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_PROJECTS_PACKAGE_ENFORCEMENT','enforced');
 expect((await metricCatalogFor(db,f.head)).find(row=>row.id==='routines')?.available).toBe(true);expect((await readExecutiveMetricProjection(db,f.head,'routines',filters(),'default')).raw).toEqual([{label:'Published',value:'1'}]);await purchase();expect((await readExecutiveMetricProjection(db,f.head,'routines',filters(),'default')).raw).toEqual([{label:'Published',value:'1'}]);await purchase('work-routines');await purchase('work-routines','draining');await purchase('work','draining');const projection=await readExecutiveMetricProjection(db,f.head,'routines',filters(),'default');expect(projection.raw).toEqual([{label:'Published',value:'2'}]);expect((await projection.source({label:'Published',page:1},'2')).rows).toHaveLength(2);
});
it('intersects the actual release decision with purchased ordinary Task records in the pre-limit owner SQL',async()=>{
 const {workSourceReadScope}=await import('@erpx/operations-server/public/record-purchases');const id=await task();await record(id);await purchase();vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');
 const select=async()=>{const scope=await workSourceReadScope(db,f.head,'records');return (await db.prepare(`SELECT workspace_records.id FROM workspace_records WHERE company_id=? AND ${scope.where}`).bind(f.company,...scope.args).all<{id:string}>()).results.map(row=>row.id);};
 expect(await select()).toEqual([id]);vi.stubEnv('NODE_ENV','production');expect(await select()).toEqual([]);vi.stubEnv('NODE_ENV','test');expect(await select()).toEqual([id]);expect((await readCompanyPackageGrants(db,f.company)).map(row=>[row.packageId,row.state])).toEqual([['work','active']]);
});

it('reuses the current included Social owner policy for actual Project-derived ordinary Task projections without a Social purchase',async()=>{
 const {savePostDraft,publishPost}=await import('@erpx/collaboration-server/public/social-home'),{sourceSnapshot}=await import('@erpx/collaboration-server/public/social-source');
 await purchase();await purchase('projects');vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_PROJECTS_PACKAGE_ENFORCEMENT','enforced');
 const project=await seedProjectFor(db,f.owner,null,projectSchema.parse({title:'Original native conversation Project',memberUserIds:[f.head.userId]}),key()),draft=await savePostDraft(db,f.owner,null,{body:'Actual native Project conversation source',audience:{kind:'company'},sources:[{kind:'staff_project',id:String(project.id)}],purpose:'update',expectedVersion:1},key()),post=await publishPost(db,f.owner,draft.id,draft.version,key()),snapshot=await sourceSnapshot(db,f.owner,post.id,[]),created=await saveTask(db,f.owner,null,taskSchema.parse({title:'Actual ordinary source-derived Task',assigneeUserId:f.head.userId,startApprovers:[],completionApprovers:[]}),key(),false,{postId:post.id,sourceVersion:snapshot.post.version,sourceHash:snapshot.hash,commentIds:[],aiDraftId:null}),id=String(created.id);await record(id,0,f.head);await db.prepare('UPDATE staff_tasks SET due_at=? WHERE id=?').bind(Date.now()-60000,id).run();
 await seedInboxEvent(db,{key:key(),companyId:f.company,sourceType:'task',sourceId:id,sourceVersion:1,category:'work',preview:'Actual included conversation Task',recipientIds:[f.head.userId]});
 expect((await recordsPage(f.head,'operations','exceptions',{},null)).items.map(row=>row.id)).toEqual([id]);expect((await listStaffNotifications(db,f.head)).some(row=>row.record_id===id)).toBe(true);expect((await inboxPageNative(f.head,{view:'all'})).items.some(row=>row.sourceId===id)).toBe(true);const projection=await readExecutiveMetricProjection(db,f.head,'open-operations-exceptions',filters(),'default');expect(projection.raw).toEqual([{label:'Overdue operational tasks',value:'1'}]);
 await seedProjectFor(db,f.owner,String(project.id),projectSchema.parse({title:'Original native conversation Project',memberUserIds:[],expectedVersion:1}),key());
 expect((await recordsPage(f.head,'operations','exceptions',{},null)).items).toEqual([]);await expect(getRecordTitle(f.head,'operations',id,null)).rejects.toMatchObject({status:404});expect((await listStaffNotifications(db,f.head)).some(row=>row.record_id===id)).toBe(false);expect((await inboxPageNative(f.head,{view:'all'})).items.some(row=>row.sourceId===id)).toBe(false);expect((await projection.source({label:'Overdue operational tasks',page:1},'1')).rows).toEqual([]);expect((await readCompanyPackageGrants(db,f.company)).map(row=>row.packageId).sort()).toEqual(['projects','work']);
});

it('filters actual Handbook publication and appointed draft authority before both notice limits without licensing a missing article label',async()=>{
 const now=Date.now(),publishedId=`handbook-published-${key()}`,draftId=`handbook-draft-${key()}`;
 await db.batch([
  db.prepare("INSERT INTO handbook_articles(id,company_id,version,draft_revision,published_revision,archived,created_by,created_at,updated_at) VALUES(?,?,2,1,1,0,?,?,?)").bind(publishedId,f.company,f.owner.userId,now,now),
  db.prepare("INSERT INTO handbook_revisions(company_id,article_id,revision,title,category,body,created_by,created_at,published_by,published_at) VALUES(?,?,1,'Actual published handbook source','policy','Original employee guidance',?,?,?,?)").bind(f.company,publishedId,f.owner.userId,now,f.owner.userId,now),
  db.prepare("INSERT INTO handbook_articles(id,company_id,version,draft_revision,published_revision,archived,created_by,created_at,updated_at) VALUES(?,?,1,1,NULL,0,?,?,?)").bind(draftId,f.company,f.owner.userId,now,now),
  db.prepare("INSERT INTO handbook_revisions(company_id,article_id,revision,title,category,body,created_by,created_at) VALUES(?,?,1,'Private handbook draft','policy','Unpublished confidential text',?,?)").bind(f.company,draftId,f.owner.userId,now),
 ]);
 for(let index=0;index<106;index++){const id=index===0?publishedId:index%2?draftId:key(),message=index===0?'Original published guidance':'Private or missing handbook notice';await db.prepare("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,'handbook',?,?,?,?)").bind(key(),f.company,f.head.userId,id,index+1,message,Date.now()+index).run();await seedInboxEvent(db,{key:key(),companyId:f.company,sourceType:'handbook',sourceId:id,sourceVersion:1,category:'work',preview:message,recipientIds:[f.head.userId]});}
 vi.stubEnv('ERPX_APPS_PACKAGE_ENFORCEMENT','enforced');expect((await listStaffNotifications(db,f.head)).filter(row=>row.record_type==='handbook')).toEqual([]);expect((await inboxPageNative(f.head,{view:'all'})).items.filter(row=>row.sourceType==='handbook')).toEqual([]);
 await purchase();const notices=await listStaffNotifications(db,f.head);expect(notices.filter(row=>row.record_type==='handbook').map(row=>row.record_id)).toEqual([publishedId]);expect((await notificationsPage(db,f.head,{view:'all'})).items.filter(row=>row.record_type==='handbook').map(row=>row.record_id)).toEqual([publishedId]);
 // The original Inbox retains both the native delivery and its distinct
 // legacy Staff notification; they reference the same authorized source.
 expect((await inboxPageNative(f.head,{view:'all'})).items.filter(row=>row.sourceType==='handbook').map(row=>row.sourceId)).toEqual([publishedId,publishedId]);
 await db.prepare("INSERT INTO handbook_editors(company_id,user_id,granted_by,granted_at) VALUES(?,?,?,?) ON CONFLICT(company_id,user_id) DO UPDATE SET granted_by=excluded.granted_by,granted_at=excluded.granted_at").bind(f.company,f.head.userId,f.owner.userId,Date.now()).run();expect((await listStaffNotifications(db,f.head)).some(row=>row.record_id===draftId)).toBe(true);await db.prepare("DELETE FROM handbook_editors WHERE company_id=? AND user_id=?").bind(f.company,f.head.userId).run();expect((await listStaffNotifications(db,f.head)).some(row=>row.record_id===draftId)).toBe(false);await db.prepare("UPDATE handbook_articles SET archived=1,version=version+1,updated_at=? WHERE id=?").bind(Date.now(),publishedId).run();expect((await inboxPageNative(f.head,{view:'all'})).items.filter(row=>row.sourceType==='handbook')).toEqual([]);
});
