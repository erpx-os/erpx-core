import {beforeAll,expect,it,vi} from 'vitest';
import {env,applyMigrations} from "../../support/runtime-env";
import {selectWorkRole,readWorkSelection,restoreWorkSelection} from "@erpx/work-projection-server/public/work-role-store";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {commitWorkContextCommand} from "../../support/helpers/native-workflow-commit";
import {productSsoFixture} from "../../support/product-sso-store-oracle";
vi.mock('next/headers', () => ({ headers: async () => (globalThis as { __workHeaders?: Headers }).__workHeaders ?? new Headers({ host: 'acme.jesadakorn.com', origin: 'https://acme.jesadakorn.com' }) }));
const db=env.H001_DB;
const WORK_HOST = 'acme.jesadakorn.com';
const WORK_AUDIENCE = `holding:development:h001:${WORK_HOST}`;
// Native work-role selection verifies a real Account proof; mint a central
// session + product-SSO child token per fixture user (inventory-transit pattern).
async function mintSession(userId: string) {
  const control = env.CONTROL_DB, now = Date.now(), createdAt = new Date(now - 1000), expiresAt = new Date(now + 3600000);
  await control.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING').bind(userId, 'Work context fixture', `${userId}@example.test`, 1, now, now).run();
  const parentId = crypto.randomUUID();
  await control.prepare('INSERT INTO session(id,token,"userId","createdAt","updatedAt","expiresAt") VALUES(?,?,?,?,?,?)').bind(parentId, crypto.randomUUID(), userId, createdAt.toISOString(), createdAt.toISOString(), expiresAt.toISOString()).run();
  const deviceBrowser = crypto.randomUUID();
  await control.prepare('INSERT INTO account_device_browsers(id,active_session_id,revision,updated_at) VALUES(?,?,1,?)').bind(deviceBrowser, parentId, createdAt.getTime()).run();
  await control.prepare('INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES(?,?,?)').bind(parentId, deviceBrowser, crypto.randomUUID()).run();
  const store = productSsoFixture(control, 'development', { [WORK_AUDIENCE]: `https://${WORK_HOST}` });
  await store.registerCentral({ id: parentId, createdAt, expiresAt });
  const browser = await store.start(WORK_AUDIENCE);
  const grant = await store.authorize({ transactionId: browser.id, state: browser.state, challenge: browser.challenge, parentSessionId: parentId });
  const child = await store.consume({ audience: WORK_AUDIENCE, code: grant.code, state: browser.state, browserCookie: browser.browserCookie });
  const headers = new Headers({ host: WORK_HOST, origin: `https://${WORK_HOST}`, cookie: `__Host-erpx-product=${child.token}` });
  (globalThis as { __workHeaders?: Headers }).__workHeaders = headers;
  return { sessionId: child.sessionId, headers, expiresAt: typeof child.expiresAt === 'number' ? child.expiresAt : (child.expiresAt as unknown as Date).getTime() };
}

beforeAll(()=>applyMigrations(db,env.STAFF_TEST_MIGRATIONS));
async function fixture(){
 const companyId=crypto.randomUUID(),userId=crypto.randomUUID(),primary=await mintSession(userId);
 await db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES(?,'company',?,'Role test',?)").bind(companyId,companyId,companyId).run();
 const grants=Object.fromEntries(['employee','finance_approver','holding_owner','treasury'].map(role=>[role,crypto.randomUUID()]));
 for(const [role,id] of Object.entries(grants))await db.prepare("INSERT INTO assignments(id,user_id,role,company_id,modules_json,scope_kind,valid_from,valid_until) VALUES(?,?,?,?, '[]','holding',0,9999999999999)").bind(id,userId,role,companyId).run();
 let otherCache:Awaited<ReturnType<typeof mintSession>>|undefined;const otherDevice=async()=>otherCache??=await mintSession(userId);
 const choose=async(role:string,revision:number,device?:Awaited<ReturnType<typeof mintSession>>)=>{const s=device??primary;return selectWorkRole(db,{sessionId:s.sessionId,userId,companyId,assignmentId:grants[role],assignmentVersion:1,revision,expiresAt:s.expiresAt},s.headers);};
 const actor=(role:string,revision:number)=>({userId,companyId,assignmentId:grants[role],role,branchId:null,departmentId:null,authority:{sessionId:primary.sessionId,revision,assignmentVersion:1}});
 const write=(role:string,revision:number,key=crypto.randomUUID())=>commitWorkContextCommand(db,actor(role,revision),key,'context.test.write',{},key,1,{id:key},[db.prepare("INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES(?,?,'Test','2026-01-01','2026-12-31',0)").bind(key,companyId)]);
 return {companyId,userId,sessionId:primary.sessionId,headers:primary.headers,grants,choose,actor,write,otherDevice,newSession:()=>mintSession(userId)};
}
it('requires one explicit assignment and atomically rejects a stale selector',async()=>{
 const f=await fixture();expect(await readWorkSelection(db,f.sessionId,f.userId,f.companyId,f.headers)).toBeNull();
 const results=await Promise.allSettled([f.choose('employee',0),f.choose('holding_owner',0)]);
 expect(results.filter(r=>r.status==='fulfilled')).toHaveLength(1);
 expect(results.find(r=>r.status==='rejected')).toMatchObject({reason:{code:'WORK_CONTEXT_CHANGED'}});
 expect((await readWorkSelection(db,f.sessionId,f.userId,f.companyId,f.headers))?.revision).toBe(1);
});
it('rejects stale writes before recording data, receipts or decisions',async()=>{
 const f=await fixture();await f.choose('finance_approver',0);await f.choose('employee',1);
 const key=crypto.randomUUID();await expect(f.write('finance_approver',1,key)).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});
 expect(await db.prepare('SELECT 1 FROM finance_periods WHERE id=?').bind(key).first()).toBeNull();
 expect(await db.prepare('SELECT 1 FROM command_receipts WHERE command_id=?').bind(key).first()).toBeNull();
});
it('shares context within a session while separating devices and companies',async()=>{
 const f=await fixture(),otherDevice=await f.otherDevice();await f.choose('employee',0);await f.choose('treasury',0,otherDevice);
 expect((await readWorkSelection(db,f.sessionId,f.userId,f.companyId,f.headers))?.assignment_id).toBe(f.grants.employee);
 expect((await readWorkSelection(db,otherDevice.sessionId,f.userId,f.companyId,otherDevice.headers))?.assignment_id).toBe(f.grants.treasury);
 const other=await fixture();await other.choose('holding_owner',0);
 expect((await readWorkSelection(db,f.sessionId,f.userId,f.companyId,f.headers))?.assignment_id).toBe(f.grants.employee);
});
it('preserves the actual authority in audit and prevents cross-role replay',async()=>{
 const f=await fixture();await f.choose('finance_approver',0);const key=crypto.randomUUID();await f.write('finance_approver',1,key);
 expect(await replayCommand(db,f.actor('finance_approver',1),key,'context.test.write',key,{})).toEqual({id:key});
 const audit=await db.prepare('SELECT authority_json FROM audit_events WHERE command_id=?').bind(key).first<{authority_json:string}>();
 expect(JSON.parse(audit!.authority_json)).toMatchObject({role:'finance_approver',assignmentId:f.grants.finance_approver,assignmentVersion:1,revision:1,scopeKind:"holding",scopeNodeId:null});
 await f.choose('employee',1);
 await expect(replayCommand(db,f.actor('employee',2),key,'context.test.write',key,{})).rejects.toMatchObject({code:'IDEMPOTENCY_CONFLICT'});
 await expect(replayCommand(db,f.actor('finance_approver',1),key,'context.test.write',key,{})).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});
});
it('never writes under an invisible role when a role switch races a command',async()=>{
 const f=await fixture();await f.choose('finance_approver',0);const key=crypto.randomUUID();
 const [write,selection]=await Promise.allSettled([f.write('finance_approver',1,key),f.choose('employee',1)]);
 expect(selection.status).toBe('fulfilled');
 const saved=await db.prepare('SELECT 1 FROM finance_periods WHERE id=?').bind(key).first();
 if(write.status==='fulfilled')expect(saved).not.toBeNull();else{expect(write.reason).toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(saved).toBeNull();}
 expect((await readWorkSelection(db,f.sessionId,f.userId,f.companyId,f.headers))?.assignment_id).toBe(f.grants.employee);
});
it('allows recovery after revocation without using the revoked assignment',async()=>{
 const f=await fixture();await f.choose('finance_approver',0);
 await db.prepare('UPDATE assignments SET revoked_at=?,version=version+1 WHERE id=?').bind(Date.now(),f.grants.finance_approver).run();
 await expect(f.write('finance_approver',1)).rejects.toMatchObject({status:409});
 await expect(f.choose('finance_approver',1)).rejects.toMatchObject({code:'ASSIGNMENT_UNAVAILABLE'});
 expect((await f.choose('employee',1)).revision).toBe(2);
});
it('rejects expired, future, changed and foreign assignments',async()=>{
 const f=await fixture(),other=await fixture();
 for(const [patch,code] of [['valid_until=1','ASSIGNMENT_UNAVAILABLE'],['valid_from=9999999999998','ASSIGNMENT_UNAVAILABLE'],['version=2','WORK_CONTEXT_CHANGED']] as const){
 await db.prepare(`UPDATE assignments SET valid_from=0,valid_until=9999999999999,version=1 WHERE id=?`).bind(f.grants.employee).run();
 await db.prepare(`UPDATE assignments SET ${patch} WHERE id=?`).bind(f.grants.employee).run();
 await expect(f.choose('employee',0)).rejects.toMatchObject({code});
 }
 await expect(selectWorkRole(db,{sessionId:f.sessionId,userId:f.userId,companyId:f.companyId,assignmentId:other.grants.employee,assignmentVersion:1,revision:0,expiresAt:Date.now()+60000},f.headers)).rejects.toMatchObject({code:'ASSIGNMENT_UNAVAILABLE'});
});

it('separates identically named branch assignments and inherits only into their own departments',async()=>{
 const f=await fixture(),branch=crypto.randomUUID(),otherBranch=crypto.randomUUID(),department=crypto.randomUUID();
 for(const id of [branch,otherBranch])await db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'branch',?,'Branch',?,?,?)").bind(id,id,f.companyId,f.companyId,id).run();
 await db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'department',?,'Department',?,?,?)").bind(department,department,branch,f.companyId,branch).run();
 await db.prepare("UPDATE assignments SET scope_kind='branch',scope_node_id=?,branch_id=? WHERE id=?").bind(branch,branch,f.grants.employee).run();
 const twin=crypto.randomUUID();await db.prepare("INSERT INTO assignments(id,user_id,role,company_id,modules_json,scope_kind,scope_node_id,branch_id,valid_from,valid_until) VALUES(?,?,'employee',?,'[]','branch',?,?,0,9999999999999)").bind(twin,f.userId,f.companyId,otherBranch,otherBranch).run();
 await f.choose('employee',0);
 const childActor={...f.actor('employee',1),branchId:branch,departmentId:department};
 const key=crypto.randomUUID();await commitWorkContextCommand(db,childActor,key,'context.test.inherit',{},key,1,{id:key},[]);
 await expect(commitWorkContextCommand(db,{...childActor,branchId:otherBranch,departmentId:null},crypto.randomUUID(),'context.test.crossBranch',{},'none',1,{},[])).rejects.toMatchObject({status:409});
 await selectWorkRole(db,{sessionId:f.sessionId,userId:f.userId,companyId:f.companyId,assignmentId:twin,assignmentVersion:1,revision:1,expiresAt:Date.now()+60000},f.headers);
 await expect(commitWorkContextCommand(db,childActor,crypto.randomUUID(),'context.test.oldBranch',{},'none',1,{},[])).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});
});

it('restores a saved role into a new session without changing an existing session',async()=>{
 const f=await fixture();await f.choose('finance_approver',0);
 const assignments=[{id:f.grants.finance_approver,version:1},{id:f.grants.employee,version:1}];
 const restoredSession=await f.newSession(),input={sessionId:restoredSession.sessionId,userId:f.userId,companyId:f.companyId,expiresAt:restoredSession.expiresAt};
 const restored=await restoreWorkSelection(db,input,assignments,restoredSession.headers);
 expect(restored).toMatchObject({assignment_id:f.grants.finance_approver,revision:1});
 await f.choose('employee',1);
 expect((await restoreWorkSelection(db,input,assignments,restoredSession.headers))?.assignment_id).toBe(f.grants.finance_approver);
 const freshSession=await f.newSession();expect((await restoreWorkSelection(db,{sessionId:freshSession.sessionId,userId:f.userId,companyId:f.companyId,expiresAt:freshSession.expiresAt},assignments,freshSession.headers))?.assignment_id).toBe(f.grants.employee);
});
it('never restores an expired, revoked, or changed saved grant',async()=>{
 for(const change of ["revoked_at=1","valid_until=1","version=version+1"]){
 const f=await fixture();await f.choose('finance_approver',0);
 await db.prepare(`UPDATE assignments SET ${change} WHERE id=?`).bind(f.grants.finance_approver).run();
 const restoredSession=await f.newSession();
 const result=await restoreWorkSelection(db,{sessionId:restoredSession.sessionId,userId:f.userId,companyId:f.companyId,expiresAt:restoredSession.expiresAt},[{id:f.grants.finance_approver,version:1}],restoredSession.headers);
 expect(result).toBeNull();
 }
});
it('concurrent restoration initializes one revision and retains an audit trail',async()=>{
 const f=await fixture();await f.choose('employee',0);
 const restoredSession=await f.newSession(),input={sessionId:restoredSession.sessionId,userId:f.userId,companyId:f.companyId,expiresAt:restoredSession.expiresAt};
 const results=await Promise.all([restoreWorkSelection(db,input,[{id:f.grants.employee,version:1}],restoredSession.headers),restoreWorkSelection(db,input,[{id:f.grants.employee,version:1}],restoredSession.headers)]);
 expect(results.every(r=>r?.revision===1)).toBe(true);
 const audit=await db.prepare("SELECT purpose FROM audit_events WHERE actor_id=? AND purpose='Restored saved work assignment for a new session'").bind(f.userId).all();
 expect(audit.results).toHaveLength(1);
});
