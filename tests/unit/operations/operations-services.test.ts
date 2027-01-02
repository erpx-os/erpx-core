import {describe,expect,test,vi} from 'vitest';
// FU-C3 operations cutover: live purchased predicate now plans through the
// async native client; answer it with the frozen sync builder so this suite
// keeps asserting byte-identical composition (r25 precedent).
vi.mock('@erpx/commercial-server/adapters/native-owner-read', async (importOriginal) => {
  const original = await importOriginal<typeof import('@erpx/commercial-server/adapters/native-owner-read')>();
  const builder = await import('@erpx/commercial-server/adapters/purchased-capability-sql');
  return {
    ...original,
    nativeCommercialCapabilityPredicate: async (company: string, capability: string, purpose: Parameters<typeof builder.purchasedCapabilityPredicate>[2], now: string) =>
      builder.purchasedCapabilityPredicate(company, capability, purpose, now),
  };
});
import {createStaffPolicyApplication,type StaffPolicyRepository} from "@erpx/operations-server/application/staff-policy";
import {createStaffTasksApplication,type StaffTasksRepository} from "@erpx/operations-server/application/staff-tasks";
import {createOperationsExceptionsApplication} from "@erpx/operations-server/application/operations-exceptions";
type StaffPolicyPorts<Effect> = Parameters<typeof createStaffPolicyApplication<Effect>>[0];
type StaffTasksPorts<Effect> = Parameters<typeof createStaffTasksApplication<Effect>>[0];
type OperationsExceptionsPorts<Effect> = Parameters<typeof createOperationsExceptionsApplication<Effect>>[0];
import {reportingChain,type StaffPerson} from "@erpx/operations-server/domain/staff-policy";
import type {TaskRow} from "@erpx/operations-server/domain/staff-tasks";
import {handoverPublishSchema,peopleInScope,type HandoverView} from "@erpx/operations-server/domain/handover";
import {bangkokToday} from "@erpx/operations-server/domain/handover-time";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {WorkSnapshot} from "@erpx/work-projection-server/public/work-items";
import type {OperationsCommands} from "@erpx/operations-server/domain/commands";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
const actor:WorkContext={userId:'owner',name:'Owner',email:'owner@example.test',assignmentId:'assignment',role:'holding_owner',companyId:'company',branchId:null,departmentId:null,holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',scope:{kind:'holding',holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',companyId:'company'},assignmentScope:'holding',inherited:false,modules:['operations'],assignments:[],workspaces:[],authority:{sessionId:'session',revision:1,assignmentVersion:1}};
function strict<Ports extends object>(facts:Partial<Ports>):Ports{return new Proxy(facts,{get(target,name){if(name in target)return target[name as keyof Ports];return ()=>{throw Error('Unexpected port: '+String(name));};}}) as Ports;}
const commands:OperationsCommands<string>={replay:async()=>null,commit:async(_a,_key,_operation,_input,_id,_version,result)=>result};
const person=(id:string,patch:Partial<StaffPerson>={}):StaffPerson=>({person_id:id,user_id:'user-'+id,legal_name:id,engagement_id:'engagement-'+id,engagement_version:1,company_id:'company',branch_id:null,department_id:null,worker_type:'employee',start_date:'2020-01-01',end_date:null,manager_person_id:null,level_id:null,level_name:null,level_rank:null,...patch});
function staff(repository:Partial<StaffPolicyRepository<string>>={}){return createStaffPolicyApplication(strict<StaffPolicyPorts<string>>({repository:strict(repository),clock:{now:()=>42},policyNow:()=>42,policyRead:(_key,run)=>run()}));}
describe('Operations staff facts preserve scope and independent routes',()=>{
 test('missing and ambiguous active engagements never choose a convenient record',async()=>{for(const results of [[],[person('one'),person('two')]])await expect(staff({readReadActiveStaffResults:async()=>({results})}).activeStaff('company','user')).rejects.toMatchObject({code:'STAFF_LINK_REQUIRED'});});
 test('staff query validity bounds use one injected instant',async()=>{const read=vi.fn(async()=>({results:[]}));await staff({readStaffPeopleResults:read}).staffPeople('company',{departmentId:'department',levelId:'level'});expect(read).toHaveBeenCalledWith('company',42,42,'department','department','level','level','level');});
 test('an absent engagement returns a blocked approval route in the original company scope',async()=>{expect(await staff({readReadActiveStaffResults:async()=>({results:[]})}).requestRoute('company','user','leave')).toMatchObject({steps:[],scope:{company_id:'company',branch_id:null,department_id:null},blockedReason:expect.stringContaining('active employee')});});
 test('reporting cycles and duplicate manager engagements require correction',()=>{expect(()=>reportingChain([person('one',{manager_person_id:'two'}),person('two',{manager_person_id:'one'})],'one')).toThrowError(expect.objectContaining({code:'REPORTING_CYCLE'}));expect(()=>reportingChain([person('one',{manager_person_id:'two'}),person('two'),person('two')],'one')).toThrowError(expect.objectContaining({code:'MANAGER_UNAVAILABLE'}));});
});
const task=(patch:Partial<TaskRow>={}):TaskRow=>({id:'task',company_id:'company',branch_id:null,department_id:null,title:'Task',description:'Work',creator_user_id:'owner',assignee_user_id:'assignee',assignee_name:'Assignee',creator_name:'Owner',project_id:null,project_title:null,project_owner_id:null,due_at:null,completion_note:'',start_approvers_json:'[]',completion_approvers_json:'[]',state:'ready',blocked_reason:null,version:1,revision:1,updated_at:0,template_id:null,template_version:null,schedule_id:null,occurrence_at:null,active_delegation_id:null,active_delegate_user_id:null,active_delegate_name:null,active_delegate_expires_at:null,...patch});
function tasks(row:TaskRow|null,overrides:Partial<StaffTasksPorts<string>>={}){return createStaffTasksApplication(strict<StaffTasksPorts<string>>({repository:strict<StaffTasksRepository<string>>({readGetTaskRow:async()=>row}),commands,clock:{now:()=>42},...overrides}));}
describe('Task reads keep source visibility checks',()=>{
 test('private conversation task visibility is checked even after a repository returned a row',async()=>{const read=vi.fn(async()=>{throw Error('private source denied');});await expect(tasks(task({source_post_id:'private-post'}),{readablePost:read}).getTask(actor,'task')).rejects.toThrow('private source denied');expect(read).toHaveBeenCalledWith(actor,'private-post');});
});
describe('Workflow projection source native read',()=>{
  test('task projection source is executed by the native owner and keeps no local SQL',async()=>{
   process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
   const transport=await import('@erpx/platform-runtime-server/public/native-http');
   const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(new Response(JSON.stringify({data:{state:'ready',version:3,companyId:'company',branchId:null,departmentId:null}}),{status:200,headers:{'content-type':'application/json'}}));
   try{
    const {taskProjectionSource}=await import('@erpx/operations-server/adapters/workflow-projection-source');
    await expect(taskProjectionSource('h1','task')).resolves.toMatchObject({state:'ready',version:3,company_id:'company',branch_id:null,department_id:null});
    const call=request.mock.calls[0]!;
    expect(String(call[0])).toContain('/operations/task-projection-source');
    expect(JSON.parse(String(call[1]!.body))).toEqual({id:'task'});
    expect(String(call[1]!.body)).not.toContain('SELECT');
    expect(call[1]!.headers).toMatchObject({host:'acme.jesadakorn.com'});
    expect(call[2]).toBe(1000);
   }finally{
    request.mockRestore();
    delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
   }
  });
  test('a missing native owner row stays null and an unavailable owner fails closed',async()=>{
   process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
   const transport=await import('@erpx/platform-runtime-server/public/native-http');
   const missing=vi.spyOn(transport,'nativeRequest').mockResolvedValue(new Response(JSON.stringify({data:null}),{status:200,headers:{'content-type':'application/json'}}));
   try{
    const {taskProjectionSource}=await import('@erpx/operations-server/adapters/workflow-projection-source');
    await expect(taskProjectionSource('h1','task')).resolves.toBeNull();
   }finally{
    missing.mockRestore();
   }
   const failed=vi.spyOn(transport,'nativeRequest').mockRejectedValue(new Error('offline'));
   try{
    const {taskProjectionSource}=await import('@erpx/operations-server/adapters/workflow-projection-source');
    await expect(taskProjectionSource('h1','task')).rejects.toMatchObject({status:503,code:'OPERATIONS_TASK_PROJECTION_SOURCE_UNAVAILABLE'});
   }finally{
    failed.mockRestore();
    delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
   }
  });
});
describe('App upload task state native read',()=>{
 test('app upload task state delegates to the native owner plan and keeps no local SQL',async()=>{
  const prepare=vi.fn(()=>({bind:vi.fn()}));
  const batch=vi.fn(async()=>[{results:[{state:'ready'}],success:true,meta:{changes:0,duration:0}}]);
  const db={prepare,batch} as unknown as SqlDatabase;
  process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
  const plannedSql='SELECT state FROM staff_tasks WHERE id=? AND company_id=?';
  const transport=await import('@erpx/platform-runtime-server/public/native-http');
  const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(new Response(JSON.stringify({data:{statements:[{sql:plannedSql,values:['task','company']}]}}),{status:200,headers:{'content-type':'application/json'}}));
  try{
   const {appUploadTaskState}=await import('@erpx/operations-server/adapters/app-upload-task-source');
   await expect(appUploadTaskState(db,'task','company')).resolves.toMatchObject({state:'ready'});
   const call=request.mock.calls[0]!;
   expect(String(call[0])).toContain('/operations/command-plan');
   expect(JSON.parse(String(call[1]!.body))).toMatchObject({kind:'operations_rd_app_upload_task_state',values:['task','company']});
   expect(call[1]!.headers).toMatchObject({host:'acme.jesadakorn.com'});
   expect(call[2]).toBe(1000);
   expect(prepare).toHaveBeenCalledWith(plannedSql);
  }finally{
   request.mockRestore();
   delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
  }
 });
});
describe('Collaboration home task state native read dedupe',()=>{
 test('trackingState reuses the registered task-state plan and keeps no local SQL',async()=>{
  const prepare=vi.fn(()=>({bind:vi.fn()}));
  const batch=vi.fn(async()=>[{results:[{state:'ready'}],success:true,meta:{changes:0,duration:0}}]);
  const db={prepare,batch} as unknown as SqlDatabase;
  process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
  const plannedSql='SELECT state FROM staff_tasks WHERE id=? AND company_id=?';
  const transport=await import('@erpx/platform-runtime-server/public/native-http');
  const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(new Response(JSON.stringify({data:{statements:[{sql:plannedSql,values:['task','company']}]}}),{status:200,headers:{'content-type':'application/json'}}));
  try{
   const {collaborationHomeSources}=await import('@erpx/operations-server/adapters/collaboration-home-sources');
   await expect(collaborationHomeSources(db).trackingState('task','company')).resolves.toBe('ready');
   expect(request).toHaveBeenCalledTimes(1);
   const call=request.mock.calls[0]!;
   expect(String(call[0])).toContain('/operations/command-plan');
   expect(JSON.parse(String(call[1]!.body))).toMatchObject({kind:'operations_rd_app_upload_task_state',values:['task','company']});
   expect(call[1]!.headers).toMatchObject({host:'acme.jesadakorn.com'});
   expect(call[2]).toBe(1000);
   expect(prepare).toHaveBeenCalledWith(plannedSql);
   expect(prepare).toHaveBeenCalledTimes(1);
  }finally{
   request.mockRestore();
   delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
  }
 });
});
describe('Flow routing delegation native read',()=>{
  test('delegation reads delegate to the native owner plan and keep no local SQL',async()=>{
   const prepare=vi.fn(()=>({bind:vi.fn()}));
   const batch=vi.fn(async()=>[{results:[{delegate_user_id:'delegate'}],success:true,meta:{changes:0,duration:0}}]);
   const db={prepare,batch} as unknown as SqlDatabase;
   process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
   const plannedSql="SELECT delegate_user_id FROM staff_task_delegations WHERE company_id=? AND task_id=? AND status='active' AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint ORDER BY created_at DESC,id DESC LIMIT 1";
   const transport=await import('@erpx/platform-runtime-server/public/native-http');
   const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(new Response(JSON.stringify({data:{statements:[{sql:plannedSql,values:['company','task']}]}}),{status:200,headers:{'content-type':'application/json'}}));
   try{
    const {createFlowRoutingSourceRepository}=await import('@erpx/operations-server/adapters/workflow-flow-routing-facts');
    const repo=createFlowRoutingSourceRepository(db);
    await expect(repo.readDefinitionsDelegation('company','task')).resolves.toMatchObject({delegate_user_id:'delegate'});
    const call=request.mock.calls[0]!;
    expect(String(call[0])).toContain('/operations/command-plan');
    expect(JSON.parse(String(call[1]!.body))).toMatchObject({kind:'operations_rd_flow_definitions_delegation',values:['company','task']});
    expect(call[1]!.headers).toMatchObject({host:'acme.jesadakorn.com'});
    expect(call[2]).toBe(1000);
    expect(prepare).toHaveBeenCalledWith(plannedSql);
   }finally{
    request.mockRestore();
    delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
   }
  });
 });
describe('Beta management task owner native reads',()=>{
 test('both beta task reads are registered in the native allow-list with their exact literals',()=>{
  const rust=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(rust).toContain('pub const RD_BETA_MANAGEMENT_TASK_COMPANY: &str = "operations_rd_beta_management_task_company"');
  expect(rust).toContain('"SELECT company_id FROM staff_tasks WHERE id=?"');
  expect(rust).toContain('READ_BETA_MANAGEMENT_TASK_COMPANY,');
  expect(rust).toContain('pub const RD_BETA_MANAGEMENT_TASK_FILE_OWNER: &str = "operations_rd_beta_management_task_file_owner"');
  expect(rust).toContain('"EXISTS(SELECT 1 FROM staff_tasks t WHERE t.id=a.owner_id AND t.company_id=?)"');
  expect(rust).toContain('READ_BETA_MANAGEMENT_TASK_FILE_OWNER,');
 });
 test('the server-files consumer delegates to the native Files owner plan and keeps every bind',async()=>{
  const {createServer}=await import('node:http');
  const ownerSql='SELECT storage_bytes FROM beta_management_storage WHERE company_id=$1 AND owner_scope=$2';
  const seen:Array<{url:string;body:unknown}>=[];
  const server=createServer(async(req,res)=>{
   const chunks:Buffer[]=[];
   for await(const chunk of req)chunks.push(Buffer.from(chunk));
   seen.push({url:req.url??'',body:JSON.parse(Buffer.concat(chunks).toString('utf8'))});
   res.writeHead(200,{'content-type':'application/json'});
   res.end(JSON.stringify({data:{statements:[{sql:ownerSql,values:['c1','c2']}]}}));
  });
  await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));
  const address=server.address();
  const port=typeof address==='object'&&address?address.port:0;
  const bind=vi.fn(()=>({bind}));
  const prepare=vi.fn(()=>({bind}));
  const batch=vi.fn(async()=>[{results:[{bytes:42}],success:true,meta:{changes:0,duration:0}}]);
  const db={prepare,batch} as unknown as SqlDatabase;
  process.env.ERPX_NATIVE_FILES_CONFIG=JSON.stringify({privateBaseUrl:`http://127.0.0.1:${port}`,timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
  try{
   const {betaManagementFacts}=await import('@erpx/files-server/adapters/beta-management-facts');
   await expect(betaManagementFacts(db).files('c1','c2','c3','c4','c5','c6')).resolves.toEqual({bytes:42});
   expect(seen[0]!.url).toContain('/api/v1/holdings/acme/files/command-plan');
   expect(seen[0]!.body).toMatchObject({kind:'RD_FILES_BETA_MANAGEMENT_STORAGE',values:['c1','c2','c3','c4','c5','c6']});
   expect(prepare).toHaveBeenCalledWith(ownerSql);
   expect(bind).toHaveBeenCalledWith('c1','c2');
  }finally{
   delete process.env.ERPX_NATIVE_FILES_CONFIG;
   await new Promise<void>(resolve=>server.close(()=>resolve()));
  }
 });
});
describe('Routine template schedules native read',()=>{
 test('the template schedules read is registered in the native allow-list with its exact literal',()=>{
  const rust=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(rust).toContain('pub const RD_ROUTINE_TEMPLATE_SCHEDULES: &str = "operations_rd_routine_template_schedules"');
  expect(rust).toContain('"SELECT * FROM routine_schedules WHERE template_id=? AND company_id=? ORDER BY created_at"');
  expect(rust).toContain('READ_ROUTINE_TEMPLATE_SCHEDULES,');
 });
});
describe('Field command owner native reads',()=>{
 const nativeConfig=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
 const fieldActor={...actor,holdingId:'h1',companyId:'company'};
 const exceptionSql='SELECT source_kind FROM operations_exceptions WHERE id=? AND company_id=?';
 const policySql='SELECT source_kinds_json FROM operations_queue_policies WHERE id=? AND company_id=?';
 const plan=(sql:string,values:unknown[])=>new Response(JSON.stringify({data:{statements:[{sql,values}]}}),{status:200,headers:{'content-type':'application/json'}});
 const harness=(rows:unknown[])=>{
  const prepare=vi.fn(()=>({bind:vi.fn()}));
  const batch=vi.fn(async()=>[{results:rows,success:true,meta:{changes:0,duration:0}}]);
  const db={prepare,batch} as unknown as SqlDatabase;
  process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=nativeConfig;
  vi.resetModules();
  vi.doMock('@erpx/platform-runtime-server/public/runtime',()=>({holdingResources:async()=>({write:db})}));
  return {prepare,batch};
 };
 const restore=()=>{vi.doUnmock('@erpx/platform-runtime-server/public/runtime');vi.resetModules();delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;};
 test('exception routing delegates to the native owner plan and keeps no local SQL',async()=>{
  const {prepare}=harness([{source_kind:'field_service_order'}]);
  const transport=await import('@erpx/platform-runtime-server/public/native-http');
  const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(plan(exceptionSql,['ex','company']));
  try{
   const {nativeFieldException}=await import('../../../modules/operations/server/src/adapters/field-command-owner');
   await expect(nativeFieldException(fieldActor,'ex')).resolves.toBe(true);
   expect(JSON.parse(String(request.mock.calls[0]![1]!.body))).toMatchObject({kind:'operations_rd_field_exception',values:['ex','company']});
   expect(request.mock.calls[0]![1]!.headers).toMatchObject({host:'acme.jesadakorn.com'});
   expect(request.mock.calls[0]![2]).toBe(1000);
   expect(prepare).toHaveBeenCalledWith(exceptionSql);
  }finally{request.mockRestore();restore();}
 });
 test('a non-field exception returns false under the native plan',async()=>{
  harness([{source_kind:'staff_task'}]);
  const transport=await import('@erpx/platform-runtime-server/public/native-http');
  const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(plan(exceptionSql,['ex','company']));
  try{
   const {nativeFieldException}=await import('../../../modules/operations/server/src/adapters/field-command-owner');
   await expect(nativeFieldException(fieldActor,'ex')).resolves.toBe(false);
  }finally{request.mockRestore();restore();}
 });
 test('policy routing delegates to the native owner plan and keeps field-only semantics',async()=>{
  const {prepare}=harness([{source_kinds_json:'["field_service_order"]'}]);
  const transport=await import('@erpx/platform-runtime-server/public/native-http');
  const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(plan(policySql,['pol','company']));
  try{
   const {nativeFieldPolicy}=await import('../../../modules/operations/server/src/adapters/field-command-owner');
   await expect(nativeFieldPolicy(fieldActor,'pol')).resolves.toBe(true);
   expect(JSON.parse(String(request.mock.calls[0]![1]!.body))).toMatchObject({kind:'operations_rd_field_policy',values:['pol','company']});
   expect(request.mock.calls[0]![1]!.headers).toMatchObject({host:'acme.jesadakorn.com'});
   expect(request.mock.calls[0]![2]).toBe(1000);
   expect(prepare).toHaveBeenCalledWith(policySql);
  }finally{request.mockRestore();restore();}
 });
 test('a missing policy row returns false without a local SQL fallback',async()=>{
  harness([]);
  const transport=await import('@erpx/platform-runtime-server/public/native-http');
  const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(plan(policySql,['pol','company']));
  try{
   const {nativeFieldPolicy}=await import('../../../modules/operations/server/src/adapters/field-command-owner');
   await expect(nativeFieldPolicy(fieldActor,'pol')).resolves.toBe(false);
  }finally{request.mockRestore();restore();}
 });
});
describe('Legacy routine access retirement (Rust-owned)',()=>{
 const read=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
 test('the TS legacy-routine-access modules are gone and Rust owns both plans',()=>{
  expect(()=>read('legacy-routine-access.ts')).toThrow();
  expect(()=>readFileSync(new URL('../../../modules/operations/server/src/public/legacy-routine-access.ts',import.meta.url),'utf8')).toThrow();
  expect(read('native-operations-read.ts')).not.toContain('OPERATIONS_RD_LEGACY_ROUTINE_TEMPLATES');
  expect(read('native-operations-plan.ts')).not.toContain('OPERATIONS_LOCK_LEGACY_ROUTINE_SOURCES');
  const native=read('native_operations_read_sql.rs');
  expect(native).toContain('"operations_rd_legacy_routine_templates"');
  expect(native).toContain('SELECT t.* FROM routine_templates t WHERE t.company_id=? AND t.project_id IS NULL AND (t.published=1 OR t.creator_user_id=? OR ?=1) ORDER BY t.id');
  const plan=read('operations-caller-unit-plans.json');
  expect(plan).toContain('"operations_lock_legacy_routine_sources": "LOCK TABLE routine_templates IN SHARE MODE"');
 });
});
describe('Operations exceptions native reads',()=>{
  const nativeConfig=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
  const lane28Config=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',host:'acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
  const candidate={id:'ex',company_id:'company',branch_id:null,department_id:null,area:'a',source_kind:'staff_task',source_id:'src',source_version:1,source_reference_json:'{}',policy_id:'policy',policy_snapshot_json:'{}',title:'T',issue:'I',priority:'normal',status:'open',owner_id:'owner',escalation_owner_id:null,resolution:null,created_by:'owner',resolved_by:null,reviewed_by:null,version:1,created_at:1,updated_at:1,due_at:2};
  const candidates=()=>new Response(JSON.stringify({data:{candidates:[candidate]}}),{status:200,headers:{'content-type':'application/json'}});
  const policiesSql='SELECT * FROM operations_queue_policies WHERE company_id=? AND NOT (jsonb_typeof(source_kinds_json::jsonb)=\'array\' AND source_kinds_json::jsonb<>\'[]\'::jsonb AND source_kinds_json::jsonb <@ \'["field_service_order"]\'::jsonb) ORDER BY area,revision DESC';
  const eventsSql='SELECT * FROM operations_exception_events WHERE exception_id=? ORDER BY version';
  const plan=(sql:string,values:unknown[])=>new Response(JSON.stringify({data:{statements:[{sql,values}]}}),{status:200,headers:{'content-type':'application/json'}});
  const ex={id:'ex',source_kind:'staff_task',source_id:'src',status:'open',title:'T',issue:'I',updated_at:1,due_at:2,area:'a',owner_id:'owner',created_by:'owner',resolved_by:null,version:1};
  const harness=(policies:unknown[],events:unknown[])=>{
   const prepare=vi.fn((sql:unknown)=>({bind:()=>({sql,all:async()=>({results:[ex]})})}));
   const batch=vi.fn(async(stmts:{sql:unknown}[])=>{
    const sql=String(stmts[0]?.sql??'');
    return [{results:sql.includes('operations_queue_policies')?policies:events,success:true,meta:{changes:0,duration:0}}];
   });
   const db={prepare,batch} as unknown as SqlDatabase;
   process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=nativeConfig;
   process.env.ERPX_NATIVE_OPERATIONS_LANE28_CONFIG=lane28Config;
   vi.resetModules();
   vi.doMock('@erpx/platform-runtime-server/public/runtime',()=>({holdingResources:async()=>({write:db})}));
   vi.doMock('@erpx/identity-access-server/public/operations-operations-exceptions-facts',()=>({OperationsExceptionsIdentityAccessFacts:()=>({readOperationsWorkspaceCandidatespoliciespeople3:async()=>({results:[]})})}));
   vi.doMock('@erpx/identity-access-server/public/iam-permissions',()=>({requirePermission:()=>{}}));
   vi.doMock('@erpx/records-server/public/source-record-policy',()=>({visibleSourceRecord:async()=>({kind:'staff_task',id:'src'})}));
   return {db,prepare,batch};
  };
  const restore=()=>{
   vi.doUnmock('@erpx/platform-runtime-server/public/runtime');
   vi.doUnmock('@erpx/identity-access-server/public/operations-operations-exceptions-facts');
   vi.doUnmock('@erpx/identity-access-server/public/iam-permissions');
   vi.doUnmock('@erpx/records-server/public/source-record-policy');
   vi.resetModules();
   delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
   delete process.env.ERPX_NATIVE_OPERATIONS_LANE28_CONFIG;
  };
  test('workspace candidates come from the native sqlx owner and policies from the native plan',async()=>{
   harness([{area:'a'}],[]);
   const transport=await import('@erpx/platform-runtime-server/public/native-http');
   const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(plan(policiesSql,['company']));
   const fetchMock=vi.spyOn(globalThis,'fetch').mockImplementation(async(input:RequestInfo|URL)=>
     String(input).includes('exception-candidates') ? candidates() : plan(policiesSql,['company']));
   try{
    const {operationsWorkspace}=await import('../../../modules/operations/server/src/adapters/operations-exceptions');
    const result=await operationsWorkspace(actor);
    expect(result.policies).toHaveLength(1);
    expect(result.exceptions).toHaveLength(1);
    const kinds=[...fetchMock.mock.calls.map(call=>String(call[0])),...request.mock.calls.map(call=>String(call[0]))];
    expect(kinds.some(url=>url.includes('/operations/lane28/exception-candidates'))).toBe(true);
    expect(kinds.some(url=>url.includes('/operations/command-plan'))).toBe(true);
    expect(request.mock.calls.some(call=>JSON.parse(String(call[1]!.body)).kind==='operations_rd_operations_queue_policies')).toBe(true);
   }finally{request.mockRestore();fetchMock.mockRestore();restore();}
  });
  test('workspace queue policies delegate to the native owner plan without local SQL',async()=>{
   harness([{area:'a'}],[]);
   const transport=await import('@erpx/platform-runtime-server/public/native-http');
   const request=vi.spyOn(transport,'nativeRequest').mockResolvedValue(plan(policiesSql,['company']));
   const fetchMock=vi.spyOn(globalThis,'fetch').mockImplementation(async(input:RequestInfo|URL)=>
     String(input).includes('exception-candidates') ? candidates() : plan(policiesSql,['company']));
   try{
    const {operationsWorkspace}=await import('../../../modules/operations/server/src/adapters/operations-exceptions');
    const result=await operationsWorkspace(actor);
    expect(result.policies).toHaveLength(1);
    expect(result.exceptions).toHaveLength(1);
    const kinds=[...fetchMock.mock.calls.map(call=>String(call[0])),...request.mock.calls.map(call=>String(call[0]))];
    expect(kinds.some(url=>url.includes('/operations/lane28/exception-candidates'))).toBe(true);
    expect(kinds.some(url=>url.includes('/operations/command-plan'))).toBe(true);
    expect(request.mock.calls.some(call=>JSON.parse(String(call[1]!.body)).kind==='operations_rd_operations_queue_policies')).toBe(true);
   }finally{request.mockRestore();fetchMock.mockRestore();restore();}
  });
  test('exception detail history delegates to the native owner plan without local SQL',async()=>{
   harness([],[{version:1,action:'open'}]);
   const transport=await import('@erpx/platform-runtime-server/public/native-http');
   const request=vi.spyOn(transport,'nativeRequest').mockImplementation(async(_url:URL,init:{body?:string|Uint8Array})=>{
    const kind=JSON.parse(String(init.body)).kind;
    return plan(kind==='operations_rd_operations_exception_events'?eventsSql:policiesSql,['ex']);
   });
   const fetchMock=vi.spyOn(globalThis,'fetch').mockImplementation(async(input:RequestInfo|URL)=>{
    if(String(input).includes('exception-candidates'))return candidates();
    return plan(policiesSql,['ex']);
   });
   try{
    const {operationsExceptionDetail}=await import('../../../modules/operations/server/src/adapters/operations-exceptions');
    const result=await operationsExceptionDetail(actor,'ex');
    expect(result.history).toHaveLength(1);
    const kinds=request.mock.calls.flatMap(call=>{
      const body=call[1]?.body;
      if(typeof body!=='string')return [];
      try{return [String(JSON.parse(body).kind)];}catch{return [];}
    });
    expect(kinds).toContain('operations_rd_operations_exception_events');
   }finally{request.mockRestore();fetchMock.mockRestore();restore();}
  });
 });
describe('Handover source and colleague constraints',()=>{
 test('Bangkok day derives entirely from the supplied instant',()=>{expect(bangkokToday(Date.UTC(2026,0,1,20))).toBe('2026-01-02');});
 test('duplicate recipients and source references fail validation',()=>{const source={id:'task',sourceVersion:1,kind:'staff_task' as const},base={date:'2026-01-02',body:'Shift report',sources:[source],recipientIds:['colleague']};expect(handoverPublishSchema.safeParse({...base,sources:[source,source]}).success).toBe(false);expect(handoverPublishSchema.safeParse({...base,recipientIds:['colleague','colleague']}).success).toBe(false);});
 test('recipient facts are deduplicated and limited to selected branch and department',()=>{const selected={...actor,branchId:'branch',departmentId:'department'},one=person('one',{branch_id:'branch',department_id:'department'});expect(peopleInScope(selected,[one,one,person('other'),person('self',{user_id:'owner',branch_id:'branch',department_id:'department'})])).toEqual([one]);});
});
test('Operations module access fails before database resource preparation',async()=>{const app=createOperationsExceptionsApplication(strict<OperationsExceptionsPorts<string>>({requirePermission:a=>a}));await expect(app.operationsWorkspace({...actor,modules:[]})).rejects.toMatchObject({code:'MODULE_FORBIDDEN'});});

import {createElement} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {createRoutineCommands,validRoutineReceipt,type RoutineAttempt} from '@erpx/operations-ui/lib/routine-command';
import {routineSourcePurchase} from '@erpx/operations-ui/lib/routine-purchase-controls';
import {RoutineSchedules} from '@erpx/operations-ui/components/routine-schedule-controls';
import {RoutineCommandFeedback} from '@erpx/operations-ui/components/routine-command-feedback';
import type {useRoutineCommand} from '@erpx/operations-ui/components/use-routine-command';
import type {TemplateRow,ScheduleRow} from '@erpx/operations-server/domain/routines';
import {createStaffApiService,type StaffApiPorts} from '@erpx/work-projection-server/application/staff-api';
vi.mock('next/navigation',()=>({useRouter:()=>({push:vi.fn(),replace:vi.fn(),refresh:vi.fn()}),usePathname:()=>'/holdings/holding/projects-routines/routines',useSearchParams:()=>new URLSearchParams()}));
const routineBase='/holdings/holding',routineContext='opaque-original-context',routineResponse=(data:unknown,status=200)=>Response.json({data},{status});
const routineAttempt=(path:string,input:Record<string,unknown>={}):RoutineAttempt=>({path,input,body:JSON.stringify(input),key:'key',context:routineContext,existing:false});
describe('Routine exact native receipts and uncertain submitted commands',()=>{
 test.each([
  ['routine-templates',{}, {id:'routine-key',version:1}],
  ['routine-templates/source/clone',{}, {id:'routine-key',version:1}],
  ['routine-templates/source',{expectedVersion:3},{id:'source',version:4}],
  ['routine-templates/source/schedules',{}, {id:'schedule-key',version:1,state:'paused'}],
  ['routine-templates/source/schedules/schedule',{expectedVersion:3},{id:'schedule',version:4,state:'paused'}],
  ['routine-templates/source/run',{}, {id:'task-key',version:1,state:'ready'}],
  ['routine-schedules/schedule/pause',{expectedVersion:3},{id:'schedule',version:4,state:'paused'}],
  ['routine-schedules/schedule/resume',{expectedVersion:3},{id:'schedule',version:4,state:'active'}],
  ['routine-schedules/schedule/end',{expectedVersion:3},{id:'schedule',version:4,state:'ended'}],
 ])('requires the original identity version and phase for %s', (path,input,receipt)=>{const attempt=routineAttempt(path,input);expect(validRoutineReceipt(attempt,receipt)).toBe(true);expect(validRoutineReceipt(attempt,{...receipt,id:'unrelated'})).toBe(false);expect(validRoutineReceipt(attempt,{...receipt,version:99})).toBe(false);});
 test.each([{id:'schedule',version:4,state:'active'},{id:'schedule',version:3,state:'ended'},{id:'schedule',version:4},null])('retains malformed or mismatched HTTP200: %j',async value=>{const commands=createRoutineCommands(async()=>routineResponse(value),()=> 'key'),attempt=commands.prepare('routine-schedules/schedule/end',{expectedVersion:3},undefined,routineContext,true);await expect(commands.execute(routineBase,attempt,()=>routineContext)).rejects.toThrow('acknowledgement is incomplete');expect(commands.pending()).toBe(attempt);});
 test('retains original body key and source through uncertain transport later403 and newer edits',async()=>{const send=vi.fn().mockRejectedValueOnce(Error('unknown transport')).mockResolvedValueOnce(Response.json({error:{message:'Current role revoked'}},{status:403})).mockResolvedValueOnce(routineResponse({id:'routine-key',version:1})),commands=createRoutineCommands(send,()=> 'key'),draft={title:'Submitted original source'},attempt=commands.prepare('routine-templates',draft,undefined,routineContext);await expect(commands.execute(routineBase,attempt,()=>routineContext)).rejects.toThrow('unknown transport');draft.title='Newer draft';expect(attempt.input.title).toBe('Submitted original source');expect(()=>commands.prepare('routine-templates',draft,undefined,routineContext)).toThrow('Retry the submitted routine action first');await expect(commands.execute(routineBase,attempt,()=>routineContext)).rejects.toThrow('Current role revoked');expect(commands.pending()).toBe(attempt);expect(await commands.execute(routineBase,attempt,()=>routineContext)).toEqual({result:{id:'routine-key',version:1},unchanged:true});expect(send.mock.calls.map(call=>call[1].body)).toEqual([attempt.body,attempt.body,attempt.body]);expect(send.mock.calls.map(call=>call[1].headers['Idempotency-Key'])).toEqual(['key','key','key']);expect(send.mock.calls.every(call=>call[3]==='caller')).toBe(true);});
 test('keeps later form edits and disconnected old drawers after a matching durable receipt',async()=>{let edit='submitted';const form={isConnected:true,getAttribute:()=>edit} as Pick<HTMLFormElement,'isConnected'|'getAttribute'>,send=vi.fn(async()=>{edit='newer';return routineResponse({id:'routine-key',version:1});}),commands=createRoutineCommands(send,()=> 'key'),attempt=commands.prepare('routine-templates',{},form as HTMLFormElement,routineContext);expect(await commands.execute(routineBase,attempt,()=>routineContext)).toMatchObject({unchanged:false});Object.defineProperty(form,'isConnected',{value:false});const second=createRoutineCommands(async()=>routineResponse({id:'routine-key',version:1}),()=> 'key');expect(await second.execute(routineBase,second.prepare('routine-templates',{},form as HTMLFormElement,routineContext),()=>routineContext)).toMatchObject({unchanged:false});});
 test('checks context before send and after response and never treats truncated JSON as success',async()=>{let current=routineContext;const send=vi.fn(async()=>{current='different-account-company-role';return routineResponse({id:'routine-key',version:1});}),commands=createRoutineCommands(send,()=> 'key'),attempt=commands.prepare('routine-templates',{},undefined,routineContext);await expect(commands.execute(routineBase,attempt,()=>current)).rejects.toThrow('original routine context');expect(commands.pending()).toBe(attempt);await expect(commands.execute(routineBase,attempt,()=>current)).rejects.toThrow('original routine context');expect(send).toHaveBeenCalledTimes(1);const truncated=createRoutineCommands(async()=>new Response('{"data":',{status:200}),()=> 'key'),submitted=truncated.prepare('routine-templates',{},undefined,routineContext);await expect(truncated.execute(routineBase,submitted,()=>routineContext)).rejects.toThrow();expect(truncated.pending()).toBe(submitted);});
});
const routineActive={newWork:true,settleExisting:true,history:true,revision:'active'},routineDraining={...routineActive,newWork:false},routineInactive={...routineDraining,settleExisting:false},routinePurchases={work:routineDraining,projects:routineActive,context:routineContext};
const nativeTemplate:TemplateRow={id:'template',company_id:'company',branch_id:null,department_id:null,title:'Real retained routine',description:'Source history',creator_user_id:'owner',assignee_user_id:'assignee',project_id:null,start_approvers_json:'[]',completion_approvers_json:'["reviewer"]',published:1,version:2,created_at:1,updated_at:2},nativeSchedule:ScheduleRow={id:'schedule',template_id:'template',company_id:'company',frequency:'daily',timezone:'Asia/Bangkok',occurrence_time:'09:00',start_date:'2030-01-01',end_date:null,weekday:null,month_day:null,due_offset_hours:24,state:'paused',next_occurrence_at:1893463200000,paused_at:1,last_generated_at:null,last_error:null,version:3,created_at:1,updated_at:2};
describe('Routine minimal actual source and server presentation',()=>{
 test('keeps Project-only foundation and intersects the actual old source when moving or cloning',()=>{expect(routineSourcePurchase(routinePurchases,'project','project')?.newWork).toBe(true);expect(routineSourcePurchase(routinePurchases,'project',null)?.newWork).toBe(false);expect(routineSourcePurchase({...routinePurchases,projects:routineInactive},null,'project')?.settleExisting).toBe(false);expect(routineSourcePurchase(undefined,null)).toBeUndefined();});
 test('server-renders actual schedule history and original end/unpublish controls with no private authority or queued snapshot',()=>{const html=renderToStaticMarkup(createElement(RoutineSchedules,{base:routineBase,template:nativeTemplate,schedules:[nativeSchedule],canEdit:true,purchases:routinePurchases}));expect(html).toContain('daily at');expect(html).toContain('paused');expect(html).toMatch(/disabled=""[^>]*>Resume schedule/);expect(html).toContain('End schedule');expect(html).toContain('Unpublish routine');expect(html).not.toContain('Edit paused schedule');expect(html).not.toContain('Add schedule');for(const secret of ['queuedAssignmentVersion','authority_json','sessionId','source_hash','permissions'])expect(html).not.toContain(secret);});
 test('keeps inactive actual source actions disabled while retaining normal schedule facts',()=>{const html=renderToStaticMarkup(createElement(RoutineSchedules,{base:routineBase,template:nativeTemplate,schedules:[nativeSchedule],canEdit:true,purchases:{...routinePurchases,work:routineInactive}}));expect(html).toMatch(/disabled=""[^>]*>End schedule/);expect(html).toMatch(/disabled=""[^>]*>Unpublish routine/);expect(html).toContain('Next occurrence');});
 test('keeps retained retry and saved later-draft recovery in the editor feedback under the current original role',()=>{const command:ReturnType<typeof useRoutineCommand>={send:vi.fn(async()=>null),retry:vi.fn(async()=>null),retryAttempt:routineAttempt('routine-schedules/schedule/end',{expectedVersion:3}),busy:false,error:'Unknown',notice:'Newer draft remains',saved:{receipt:{id:'schedule',version:4,state:'ended'},href:'/saved'},clearSaved:vi.fn(),retryAllowed:true},html=renderToStaticMarkup(createElement(RoutineCommandFeedback,{command}));expect(html).toContain('Retry submitted routine action');expect(html).toContain('Closing this editor does not cancel that request');expect(html).toContain('Open saved routine work');expect(html).toContain('Review retained draft');expect(html).not.toContain('Idempotency-Key');expect(renderToStaticMarkup(createElement(RoutineCommandFeedback,{command:{...command,retryAllowed:false}}))).toContain('disabled=""');});
 test('does not answer any retired routine writer on the staff API after the native run mount',async()=>{const app=createStaffApiService(strict<StaffApiPorts>({requireWorkContext:async()=>actor,openUnit:async()=>{},error:(status,code)=>Object.assign(new Error(code),{status,code})})),request=(path:string[],body:unknown)=>app('routine-templates' as Parameters<typeof app>[0],new Request('https://console-dev-erpx.jesadakorn.com/api/owner',{method:'POST',headers:{'Content-Type':'application/json','Idempotency-Key':'original-key'},body:JSON.stringify(body)}),{params:Promise.resolve({holdingSlug:'holding',path})});for(const [path,body] of [[['template','run'],{dueAt:'2026-12-01T02:00:00Z'}],[[],{title:'Gone writer'}],[['template'],{expectedVersion:1}],[['template','clone'],{}],[['template','schedules'],{}]] as const)await expect(request([...path],body)).rejects.toMatchObject({status:404,code:'NOT_FOUND'});});
});

import {createHandoverReceiptCommands,handoverReceiptMatches} from '@erpx/work-projection-ui/lib/handover-acknowledgement';
import {HandoverAcknowledgement as HandoverReceiptView} from '@erpx/work-projection-ui/components/today/handover-acknowledgement';
const handoverEndpoint='/api/v1/holdings/test/handover/post/acknowledgement';
describe('Handover current seed and exact submitted receipt',()=>{
 test('renders the matching original server receipt and draining control before hydration without a status-loading placeholder',()=>{const html=renderToStaticMarkup(createElement(HandoverReceiptView,{api:'/api/v1/holdings/test',postId:'post',version:3,contextToken:'opaque',initial:{postId:'post',postVersion:3,canAcknowledge:true,acknowledged:false,recipientCount:2,acknowledgedCount:1},purchase:{newWork:false,settleExisting:true,history:true,revision:'opaque-purchase'}}));expect(html).toContain('1 of 2 recipients confirmed receipt');expect(html).toContain('Confirm receipt');expect(html).not.toContain('Loading handover receipt');expect(html).not.toContain('authority_json');});
 test('renders retained inactive receipt counts with no new confirmation action',()=>{const html=renderToStaticMarkup(createElement(HandoverReceiptView,{api:'/api/v1/holdings/test',postId:'post',version:3,initial:{postId:'post',postVersion:3,canAcknowledge:true,acknowledged:false,recipientCount:2,acknowledgedCount:1},purchase:{newWork:false,settleExisting:false,history:true,revision:'opaque'}}));expect(html).toContain('1 of 2');expect(html).toMatch(/disabled=""/);});
 test('does not treat another source/version or malformed counts as a matching initial snapshot',()=>{const seed={postId:'post',postVersion:3,canAcknowledge:true,acknowledged:false,recipientCount:2,acknowledgedCount:1};expect(handoverReceiptMatches(seed,'post',3)).toBe(true);expect(handoverReceiptMatches(seed,'other',3)).toBe(false);expect(handoverReceiptMatches(seed,'post',4)).toBe(false);expect(handoverReceiptMatches({...seed,acknowledgedCount:3},'post',3)).toBe(false);expect(handoverReceiptMatches({...seed,recipientCount:'2'},'post',3)).toBe(false);});
 test('retries the exact original key body and rendered version after an incomplete acknowledgement',async()=>{const calls:RequestInit[]=[],commands=createHandoverReceiptCommands(async(_url,init)=>{calls.push(init!);return Response.json({data:{postId:calls.length===1?'other':'post',postVersion:3,acknowledged:true}});},()=> 'original-key'),attempt=commands.prepare(handoverEndpoint,'post',3,'original');await expect(commands.execute(attempt,()=> 'original')).rejects.toThrow(/incomplete/);expect(()=>commands.prepare(handoverEndpoint,'post',4,'original')).toThrow(/another version/);expect(await commands.execute(attempt,()=> 'original')).toMatchObject({postId:'post',postVersion:3,acknowledged:true});expect(calls[0].body).toBe('{}');expect(calls[1].body).toBe(calls[0].body);expect(new Headers(calls[0].headers).get('Idempotency-Key')).toBe(new Headers(calls[1].headers).get('Idempotency-Key'));expect(new Headers(calls[1].headers).get('x-erpx-handover-version')).toBe('3');});
 test('retains a successful-looking receipt if actual selected context changes before its acknowledgement',async()=>{let context='original';const commands=createHandoverReceiptCommands(async()=>{context='other';return Response.json({data:{postId:'post',postVersion:3,acknowledged:true}});},()=> 'key'),attempt=commands.prepare(handoverEndpoint,'post',3,context);await expect(commands.execute(attempt,()=>context)).rejects.toThrow(/account or role changed/);expect(commands.pending()).toEqual(attempt);});
 test('a first definitive current denial allows review but later denial cannot erase an uncertain original result',async()=>{let count=0;const commands=createHandoverReceiptCommands(async()=>Response.json({error:{message:'Original current recipient'}},{status:++count===1?503:403}),()=> 'key'),attempt=commands.prepare(handoverEndpoint,'post',3,'original');await expect(commands.execute(attempt,()=> 'original')).rejects.toThrow('Original current recipient');await expect(commands.execute(attempt,()=> 'original')).rejects.toThrow('Original current recipient');expect(commands.pending()).toEqual(attempt);const denied=createHandoverReceiptCommands(async()=>Response.json({error:{message:'Original current recipient'}},{status:403}),()=> 'key');await expect(denied.execute(denied.prepare(handoverEndpoint,'post',3,'original'),()=> 'original')).rejects.toThrow('Original current recipient');expect(denied.pending()).toBeNull();});
});

import {createHandoverPublishCommands,handoverPublishReceiptMatches,handoverViewMatches,type HandoverInput} from '@erpx/work-projection-ui/lib/handover-command';
const handoverPublishInput:HandoverInput={date:'2026-10-16',body:'Original reviewed handover',sources:[{id:'task',sourceVersion:3,kind:'staff_task'}],recipientIds:['receiver']},handoverPublishKey='11111111-1111-4111-8111-111111111111';
const publishedHandover={id:`post-post-draft-${handoverPublishKey}`,version:1};
describe('Handover publication exact recovery and retained newer drafts',()=>{
 test.each([null,{id:'unrelated',version:1},{id:publishedHandover.id},{...publishedHandover,version:2}])('retains original submission on incomplete or foreign successful receipt %j',async value=>{const command=createHandoverPublishCommands(async()=>Response.json({data:value}),()=>handoverPublishKey),attempt=command.prepare('/handover',handoverPublishInput,'original-context',2);await expect(command.execute(attempt,()=> 'original-context',()=>2)).rejects.toThrow('acknowledgement is incomplete');expect(command.pending()).toBe(attempt);expect(handoverPublishReceiptMatches(attempt,publishedHandover)).toBe(true);});
 test('retries the exact committed body and key while later edited content remains a separate draft',async()=>{const calls:RequestInit[]=[],input=structuredClone(handoverPublishInput),command=createHandoverPublishCommands(async(_url,init)=>{calls.push(init!);if(calls.length===1)throw Error('unknown transport');return Response.json({data:publishedHandover});},()=>handoverPublishKey),attempt=command.prepare('/handover',input,'context',2);await expect(command.execute(attempt,()=> 'context',()=>2)).rejects.toThrow('unknown transport');input.body='Newer private draft';input.recipientIds.push('new-recipient');expect(()=>command.prepare('/handover',input,'context',3)).toThrow('Retry the submitted handover first');const reply=await command.execute(attempt,()=> 'context',()=>3);expect(reply).toEqual({receipt:publishedHandover,unchanged:false});expect(calls[0].body).toBe(calls[1].body);expect(JSON.parse(String(calls[1].body))).toEqual(handoverPublishInput);expect(new Headers(calls[0].headers).get('Idempotency-Key')).toBe(handoverPublishKey);expect(new Headers(calls[1].headers).get('Idempotency-Key')).toBe(handoverPublishKey);expect(command.pending()).toBeNull();});
 test('acknowledges only a captured unchanged editor generation',async()=>{const command=createHandoverPublishCommands(async()=>Response.json({data:publishedHandover}),()=>handoverPublishKey),attempt=command.prepare('/handover',handoverPublishInput,'context',2);expect(await command.execute(attempt,()=> 'context',()=>2)).toEqual({receipt:publishedHandover,unchanged:true});});
 test('never sends under another role and retains a successful-looking late response after context loss',async()=>{let calls=0,context='original';const command=createHandoverPublishCommands(async()=>{calls++;context='changed';return Response.json({data:publishedHandover});},()=>handoverPublishKey),attempt=command.prepare('/handover',handoverPublishInput,context,1);await expect(command.execute(attempt,()=> 'other',()=>1)).rejects.toThrow('original account');expect(calls).toBe(0);expect(command.pending()).toBeNull();await expect(command.execute(attempt,()=>context,()=>1)).rejects.toThrow('account or role changed');expect(command.pending()).toBe(attempt);});
 test('a first actual denial clears no unknown result while later denial preserves original recovery',async()=>{let count=0;const command=createHandoverPublishCommands(async()=>Response.json({error:{message:'Current source denied'}},{status:++count===1?503:403}),()=>handoverPublishKey),attempt=command.prepare('/handover',handoverPublishInput,'context',0);await expect(command.execute(attempt,()=> 'context',()=>0)).rejects.toThrow('Current source denied');await expect(command.execute(attempt,()=> 'context',()=>0)).rejects.toThrow('Current source denied');expect(command.pending()).toBe(attempt);const denied=createHandoverPublishCommands(async()=>Response.json({error:{message:'No current source'}},{status:403}),()=>handoverPublishKey);await expect(denied.execute(denied.prepare('/handover',handoverPublishInput,'context',0),()=> 'context',()=>0)).rejects.toThrow('No current source');expect(denied.pending()).toBeNull();});
 test('restores only the same original context endpoint and validated immutable submitted audience and source versions',async()=>{const original=createHandoverPublishCommands(async()=>{throw Error('unknown');},()=>handoverPublishKey),attempt=original.prepare('/handover',handoverPublishInput,'context',3);await expect(original.execute(attempt,()=> 'context',()=>3)).rejects.toThrow('unknown');const stored=JSON.parse(JSON.stringify(attempt)),command=createHandoverPublishCommands();expect(command.restore(stored,'/other','context')).toBeNull();expect(command.restore(stored,'/handover','other-role')).toBeNull();expect(command.restore({...stored,body:JSON.stringify({...handoverPublishInput,recipientIds:[]})},'/handover','context')).toBeNull();expect(command.restore({...stored,key:'not-native-uuid'},'/handover','context')).toBeNull();expect(command.restore(stored,'/handover','context')).toEqual({attempt,input:handoverPublishInput});expect(command.pending()).toEqual(attempt);});
 test('rejects a partial source snapshot rather than replacing the current draft or licensing missing work',()=>{const view:HandoverView={date:'2026-10-16',ownerKey:'same-owner',items:[{id:'task',title:'Task',status:'ready',href:'/staff-tasks/task',updatedAt:1,kind:'pending',sourceVersion:3,planned:false,sourceKind:'staff_task'}],defaultIds:['task'],people:[{id:'receiver',name:'Receiver'}],unavailable:false,reason:null};expect(handoverViewMatches(view)).toBe(true);expect(handoverViewMatches({...view,defaultIds:['missing']})).toBe(false);expect(handoverViewMatches({...view,items:[{...view.items[0],sourceVersion:'3'}]})).toBe(false);expect(handoverViewMatches({...view,people:[{id:'receiver'}]})).toBe(false);});
});

import {matchesOperationsReceipt} from '@erpx/operations-ui/lib/operations-work-model';
describe('original Operations acknowledgement identity',()=>{
 test('new policy and exception acknowledgements bind to their original key',()=>{
  expect(matchesOperationsReceipt('{"entity":"policy"}','original',{id:'queue-policy-original',version:1,status:'draft'})).toBe(true);
  expect(matchesOperationsReceipt('{"entity":"exception"}','original',{id:'operations-exception-original',version:1,status:'open'})).toBe(true);
  expect(matchesOperationsReceipt('{"entity":"exception"}','original',{id:'operations-exception-later',version:1,status:'open'})).toBe(false);
 });
 test('late reassignment acknowledgement uses the captured previous status',()=>{
  const body=JSON.stringify({entity:'exception',id:'original',action:'assign',expectedVersion:4});
  const receipt={id:'original',version:5,status:'in_progress'};
  expect(matchesOperationsReceipt(body,'key',receipt,'awaiting_review')).toBe(true);
  expect(matchesOperationsReceipt(body,'key',receipt,'closed')).toBe(false);
  expect(matchesOperationsReceipt(body,'key',receipt)).toBe(false);
  expect(matchesOperationsReceipt(body,'key',{...receipt,id:'another'},'awaiting_review')).toBe(false);
 });
 test('policy review and lifecycle bind their exact version and outcome',()=>{
  for(const [entity,action,status] of [['policy','publish','published'],['policy','retire','retired'],['exception','resolve','awaiting_review'],['exception','approve','resolved']]){
   const body=JSON.stringify({entity,id:'original',action,expectedVersion:2});
   expect(matchesOperationsReceipt(body,'key',{id:'original',version:3,status})).toBe(true);
   expect(matchesOperationsReceipt(body,'key',{id:'original',version:2,status})).toBe(false);
   expect(matchesOperationsReceipt(body,'key',{id:'original',version:3,status:'open'})).toBe(false);
  }
 });
});

import {fieldOnlyPolicy} from '../../../modules/operations/server/src/domain/field-ownership';
test('legacy policy partition excludes only Field-only policies and retains mixed consumers',()=>{
 expect(fieldOnlyPolicy(['field_service_order'])).toBe(true);expect(fieldOnlyPolicy(['field_service_order','field_service_order'])).toBe(true);
 for(const kinds of [[],['support_ticket'],['field_service_order','support_ticket'],['asset','field_service_order'],null,'field_service_order'])expect(fieldOnlyPolicy(kinds)).toBe(false);
});

describe('Operations staff_tasks snapshot sources are native-owned',()=>{
 test('the canonical projection is owned byte-identically by the native handover view',()=>{
  const rust=readFileSync(new URL('../../../modules/collaboration/server/src/adapters/notification_statement.rs',import.meta.url),'utf8');
  expect(rust).toContain('OPERATIONS_HANDOVER_VIEW_T_FROM');
  expect(rust).toContain('FROM (SELECT \\"id\\", \\"company_id\\", \\"branch_id\\", \\"department_id\\", \\"title\\", \\"description\\", \\"creator_user_id\\", \\"assignee_user_id\\", \\"due_at\\", \\"project_id\\", \\"completion_note\\", \\"start_approvers_json\\", \\"completion_approvers_json\\", \\"state\\", \\"blocked_reason\\", \\"revision\\", \\"version\\", \\"template_id\\", \\"template_version\\", \\"schedule_id\\", \\"occurrence_at\\", \\"created_at\\", \\"updated_at\\" FROM staff_tasks) t');
 });
 test('both TS snapshot helpers are retired',()=>{
  expect(() => readFileSync(new URL('../../../modules/operations/server/src/adapters/identity-snapshot-sources.ts',import.meta.url),'utf8')).toThrow();
  expect(() => readFileSync(new URL('../../../modules/operations/server/src/adapters/collaboration-notification-snapshot-sources.ts',import.meta.url),'utf8')).toThrow();
 });
});

import {readFileSync,readdirSync} from 'node:fs';
import {resolve} from 'node:path';
import {operationsActiveDelegationSql} from '../../../modules/operations/server/src/adapters/task-delegation-source';
import {operationsActorScopeInput,operationsActorScopeInputExists,operationsPurchasedActorScopeClockExists} from '../../../modules/operations/server/src/adapters/workforce-actor-scope-source';
import {operationsOwnerVersionExists} from '../../../modules/operations/server/src/adapters/identity-policy-version-guard';
import {packageClockSql,purchasedCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import {scheduledFeaturePredicate} from '@erpx/pms-server/public/feature-availability';
import {approverJsonExistsSql} from '../../../modules/operations/server/src/adapters/task-approver-access-source';
import {handoverSourcesReadableSql} from '../../../modules/operations/server/src/adapters/handover-policy';
import {operationsSocialTaskOriginExists} from '../../../modules/operations/server/src/adapters/social-task-origin-exists';
import {operationsProjectSourceExists} from '../../../modules/operations/server/src/adapters/project-source-exists';
import {finalRootOwnerProjectionSources as collaborationProjectionSources} from '@erpx/collaboration-server/public/final-root-owner-projection-sources';
import {setNativeProjectReadTransportForTest} from '../../../modules/projects/server/src/adapters/native-projects-read';
process.env.ERPX_NATIVE_PROJECTS_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3198',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]});
setNativeProjectReadTransportForTest(async(_url,init)=>{const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};const oracle:Record<string,string>={'projects_rd_fragment_task_owner_ht':"EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))",'projects_rd_fragment_task_member_ht':"EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)",'projects_rd_fragment_handover_hp':"SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=hp.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))"};const sql=oracle[body.kind];if(!sql)throw new Error(`unstubbed fragment kind ${body.kind}`);return new Response(JSON.stringify({data:{statements:[{sql,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});});
describe('Operations task delegation source dedupe',()=>{
 const fragment='(SELECT jsonb_agg(to_jsonb(delegation) ORDER BY delegation.id) FROM staff_task_delegations delegation WHERE delegation.task_id=t.id AND delegation.company_id=t.company_id)';
 test('the TS delegation projection is retired and the native plan owns the read',()=>{
  const delegation=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-delegation-source.ts',import.meta.url),'utf8');
  expect(delegation).not.toContain('OPERATIONS_TASK_DELEGATION_SOURCE_SQL');
  expect(delegation).not.toContain(fragment);
 });
 test('the native image plan freezes the canonical interpolation',()=>{
  const reader=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-attachment-read.ts',import.meta.url),'utf8');
  expect(reader).toContain('operations_rd_task_attachment_image');
  expect(reader).not.toContain('OPERATIONS_TASK_DELEGATION_SOURCE_SQL');
  expect(reader).not.toContain(fragment);
  const purchaser=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-attachment-purchases.ts',import.meta.url),'utf8');
  expect(purchaser).not.toMatch(/SELECT /);
  expect(purchaser).toContain('operations_rd_task_attachment_purchase_witness');
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain(fragment);
  expect(native).toContain('operations_rd_task_attachment_purchase_witness');
 });
});

describe('Operations task image template/schedule source dedupe',()=>{
 const templateFragment='(SELECT to_jsonb(template) FROM routine_templates template WHERE template.id=t.template_id AND template.company_id=t.company_id)';
 const scheduleFragment='(SELECT to_jsonb(schedule) FROM routine_schedules schedule WHERE schedule.id=t.schedule_id AND schedule.company_id=t.company_id)';
 test('the TS template and schedule projections are retired and the native plan owns both reads',()=>{
  const delegation=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-delegation-source.ts',import.meta.url),'utf8');
  expect(delegation).not.toContain('OPERATIONS_TASK_TEMPLATE_SOURCE_SQL');
  expect(delegation).not.toContain('OPERATIONS_TASK_SCHEDULE_SOURCE_SQL');
  expect(delegation).not.toContain(templateFragment);
  expect(delegation).not.toContain(scheduleFragment);
 });
 test('the native image plan freezes the canonical interpolations',()=>{
  const reader=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-attachment-read.ts',import.meta.url),'utf8');
  expect(reader).toContain('operations_rd_task_attachment_image');
  expect(reader).not.toContain('OPERATIONS_TASK_TEMPLATE_SOURCE_SQL');
  expect(reader).not.toContain('OPERATIONS_TASK_SCHEDULE_SOURCE_SQL');
  expect(reader).not.toContain(templateFragment);
  expect(reader).not.toContain(scheduleFragment);
  const purchaser=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-attachment-purchases.ts',import.meta.url),'utf8');
  expect(purchaser).not.toMatch(/SELECT /);
  expect(purchaser).toContain('operations_rd_task_attachment_purchase_witness_owned');
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain(templateFragment);
  expect(native).toContain(scheduleFragment);
  expect(native).toContain('operations_rd_task_attachment_purchase_witness_owned');
 });
});

describe('Operations workforce actor scope dedupe',()=>{
 const fragment='SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ';
 test('the canonical clause owns one byte-identical current-workforce scope read',()=>{
  expect(operationsActorScopeInputExists('${current.where}','','')).toBe(fragment+'${current.where}');
  expect(operationsActorScopeInputExists('x','','').match(/SELECT /g)).toHaveLength(2);
 });
 test('the TS workforce wrapper is retired and the native plan owns the read',()=>{
  const scope=readFileSync(new URL('../../../modules/operations/server/src/adapters/workforce-actor-scope-source.ts',import.meta.url),'utf8');
  expect(scope).not.toContain('export const workforceActorScopeSql');
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain('SQL_WORKFORCE_ACTOR_SCOPE_BASE');
  expect(native).toContain('operations_rd_workforce_actor_scope_base');
  expect(native).toContain(fragment+'EXISTS(SELECT 1 FROM assignments g');
 });
 test('the source readers use the closed native scope witness and keep no local literal',()=>{
  for(const name of ['record-purchases.ts','task-attachment-read.ts','work-task-purchases.ts']){
   const source=readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
   expect(source).toMatch(/nativeWorkforceActorScope(?:Exists|FeatureExists)\(/);
   expect(source).not.toContain(fragment);
  }
 });
});

describe('Operations task approver access dedupe',()=>{
 const startFragment='EXISTS(SELECT 1 FROM erpx_json_each(t.start_approvers_json) WHERE value=?)';
 const completionFragment='EXISTS(SELECT 1 FROM erpx_json_each(t.completion_approvers_json) WHERE value=?)';
 test('the canonical clauses are fenced byte-identically in the Rust successor',()=>{
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain(startFragment);
  expect(native).toContain(completionFragment);
 });
 test('the staff reader keeps no local approver literal',()=>{
  for(const name of ['staff-task-read.ts']){
   const source=readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
   expect(source).not.toContain('OPERATIONS_TASK_START_APPROVER_SQL');
   expect(source).not.toContain('OPERATIONS_TASK_COMPLETION_APPROVER_SQL');
   expect(source).not.toContain(startFragment);
   expect(source).not.toContain(completionFragment);
  }
 });
});

describe('Operations approver JSON exists alias/column family dedupe',()=>{
 const canonical=(alias:string,column:string,value:string)=>'EXISTS(SELECT 1 FROM erpx_json_each('+alias+'.'+column+'_approvers_json) WHERE value='+value+')';
 test('one alias/column-parameterized helper renders every prior site byte-identically',async()=>{
  const sites:[string,'start'|'completion',string][]=[['t','start','?'],['t','completion','?'],['ht','start','?'],['t','completion','v.user_id'],['project_task_record','start','v.user_id'],['project_task_record','completion','v.user_id']];
  for(const [alias,column,value] of sites)expect(approverJsonExistsSql(alias,column,value)).toBe(canonical(alias,column,value));
  {let code:unknown;try{approverJsonExistsSql('x','start','?');}catch(error){code=(error as {code?:unknown}).code;}expect(code).toBe('OPERATIONS_NATIVE_PLAN_UNAVAILABLE');}
  await expect(handoverSourcesReadableSql('x','a.user_id')).rejects.toMatchObject({code:'OPERATIONS_NATIVE_PLAN_UNAVAILABLE'});
  // Cohort `t` approver bytes are fenced in the Rust successor.
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain(canonical('t','start','?'));
  expect(native).toContain(canonical('t','completion','?'));
 });
 test('handover and project task policies compose the helper without local literals',async()=>{
  const handover=await handoverSourcesReadableSql('hp','a.user_id');
  expect(handover).toContain(canonical('ht','start','a.user_id'));
  expect(handover).toContain(canonical('ht','completion','a.user_id'));
  // Project task policy is Rust-owned: the kind fragment carries the same
  // approver EXISTS bytes for work_projection_viewer, fetched by record-purchases.
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain(canonical('project_task_record','start','work_projection_viewer.user_id'));
  expect(native).toContain(canonical('project_task_record','completion','work_projection_viewer.user_id'));
  expect(readFileSync(new URL('../../../modules/operations/server/src/adapters/record-purchases.ts',import.meta.url),'utf8')).toContain("nativeOperationsReadSql('operations_rd_work_projection_task_record_policy')");
  for(const name of ['handover-policy.ts']){
   const source=readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
   expect(source).toContain('approverJsonExistsSql(');
   expect(source).not.toContain('erpx_json_each(');
  }
 });
});

describe('Operations approval-instance image retirement',()=>{
 test('the dead image renderer is gone and the native plan owns both literals',()=>{
  const delegation=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-delegation-source.ts',import.meta.url),'utf8');
  expect(delegation).not.toContain('operationsApprovalImageSql');
  expect(delegation).not.toContain("(SELECT jsonb_agg(jsonb_build_object('instance'");
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain("'approval',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(instance)");
  for(const [name,literal] of [
   ['work-task-purchases.ts',"'approvals',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(a)"],
  ] as const){
   const source=readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
   expect(source).not.toContain(literal);
   expect(native).toContain(literal);
  }
 });
});

describe('Operations active-delegation clock window dedupe',()=>{
 const window=(select:string,alias:string,task:string,company:string,clock:string,tail='',sep=' ')=>operationsActiveDelegationSql(select,alias,task,company,clock,tail,sep);
 const projectWindow="SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=${viewer}.now_ms AND sd.expires_at>${viewer}.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1";
 const attachmentWindow="SELECT 1 FROM staff_task_delegations delegation WHERE delegation.task_id=work_task_file_source.id AND delegation.company_id=work_task_file_source.company_id AND delegation.status='active' AND delegation.starts_at<=${viewer}.now_ms AND delegation.expires_at>${viewer}.now_ms AND iam_same_person(delegation.delegate_user_id,${viewer}.user_id,delegation.company_id)";
 const clock="floor(extract(epoch FROM clock_timestamp())*1000)::bigint";
 const staffTaskWindow="SELECT sd.id,sd.delegate_user_id,sd.expires_at,sd.reason,sd.version FROM staff_task_delegations sd WHERE sd.task_id=t.id AND sd.company_id=t.company_id AND sd.status='active' AND sd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND sd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1";
 test('the canonical window renders all four callers byte-identically',()=>{
  // Cohort `sd` delegation bytes are fenced in the Rust successor.
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain('SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=t.id AND sd.company_id=t.company_id');
  expect(native).toContain('ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1');
  expect(window('sd.delegate_user_id','sd','project_task_record.id','project_task_record.company_id','${viewer}.now_ms',' ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1')).toBe(projectWindow);
  expect(window('1','delegation','work_task_file_source.id','work_task_file_source.company_id','${viewer}.now_ms',' AND iam_same_person(delegation.delegate_user_id,${viewer}.user_id,delegation.company_id)')).toBe(attachmentWindow);
  expect(window('sd.id,sd.delegate_user_id,sd.expires_at,sd.reason,sd.version','sd','t.id','t.company_id',clock,' ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1')).toBe(staffTaskWindow);
  for(const render of [()=>window('1','delegation','x','y','z')]){let code:unknown;try{render();}catch(error){code=(error as {code?:unknown}).code;}expect(code).toBe('OPERATIONS_NATIVE_PLAN_UNAVAILABLE');}
 });
 test('the project record reader fetches the Rust policy kind and keeps no local literal',()=>{
  const source=readFileSync(new URL('../../../modules/operations/server/src/adapters/record-purchases.ts',import.meta.url),'utf8');
  expect(source).toContain("nativeOperationsReadSql('operations_rd_work_projection_task_record_policy')");
  expect(source).not.toContain("projectTaskRecordPolicy('");
  expect(source).not.toContain('FROM staff_task_delegations sd WHERE sd.task_id=');
  expect(source).not.toContain('FROM staff_task_delegations delegation WHERE delegation.task_id=');
  expect(()=>readFileSync(new URL('../../../modules/operations/server/src/adapters/project-task-record-policy.ts',import.meta.url),'utf8')).toThrow();
 });
});

describe('Operations project-source history probe dedupe',()=>{
 test('the TS probe is retired and both metric gates dispatch native RD probes',()=>{
  const source=readFileSync(new URL('../../../modules/operations/server/src/adapters/record-purchases.ts',import.meta.url),'utf8');
  expect(source).not.toContain('projectSourceProbe');
  expect(source).not.toContain('OPERATIONS_SELECT_1_FROM');
  expect(source).toContain('operations_rd_metric_routine_project_probe_true');
  expect(source).not.toContain('operations_rd_record_work_probe_notask_base');
 });
 test('both metric gates keep no local literal',()=>{
  const source=readFileSync(new URL('../../../modules/operations/server/src/adapters/record-purchases.ts',import.meta.url),'utf8');
  expect(source).not.toContain("projectSourceProbe('staff_tasks',source.where)");
  expect(source).not.toContain("projectSourceProbe('routine_templates',routineScope.where)");
  expect(source).not.toContain('database.prepare');
  expect(source).not.toContain('SELECT 1 FROM staff_tasks t WHERE t.company_id=? AND t.project_id IS NOT NULL AND');
  expect(source).not.toContain('SELECT 1 FROM routine_templates t WHERE t.company_id=? AND t.project_id IS NOT NULL AND');
 });
});

describe('Operations task-image child JSON projection dedupe',()=>{
 const tpl=(outer:string)=>`(SELECT to_jsonb(template) FROM routine_templates template WHERE template.id=${outer}.template_id AND template.company_id=${outer}.company_id)`;
 const sch=(outer:string)=>`(SELECT to_jsonb(schedule) FROM routine_schedules schedule WHERE schedule.id=${outer}.schedule_id AND schedule.company_id=${outer}.company_id)`;
 const del=(alias:string,outer:string)=>`(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM staff_task_delegations ${alias} WHERE ${alias}.task_id=${outer}.id AND ${alias}.company_id=${outer}.company_id)`;
 test('the TS child projections are retired and the native plans own every site byte-identically',()=>{
  const srcSrc=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-delegation-source.ts',import.meta.url),'utf8');
  expect(srcSrc).not.toContain('operationsChildJsonSql');
  expect(srcSrc).not.toContain('operationsChildAggJsonSql');
  expect(srcSrc).not.toContain('(SELECT to_jsonb(');
  expect(srcSrc).not.toContain('(SELECT jsonb_agg(to_jsonb(');
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain(tpl('t'));
  expect(native).toContain(sch('t'));
  expect(native).toContain(del('delegation','t'));
 });
 test('the image readers compose the canonical projections and keep no local literal',()=>{
  const evalSrc=readFileSync(new URL('../../../modules/operations/server/src/adapters/people-evaluation-work-facts.ts',import.meta.url),'utf8');
  expect(evalSrc).not.toContain('operationsChildJsonSql');
  expect(evalSrc).not.toContain('operationsChildAggJsonSql');
  expect(evalSrc).not.toContain('(SELECT to_jsonb(template) FROM routine_templates template WHERE template.id=evaluation_task');
  expect(evalSrc).not.toContain('(SELECT to_jsonb(schedule) FROM routine_schedules schedule WHERE schedule.id=evaluation_task');
  expect(evalSrc).not.toContain('(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM staff_task_delegations d WHERE d.task_id=evaluation_task');
  const srcSrc=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-delegation-source.ts',import.meta.url),'utf8');
  expect(srcSrc).not.toContain("operationsChildJsonSql('routine_templates','template','template_id','t')");
  expect(srcSrc).not.toContain("operationsChildAggJsonSql('staff_task_delegations','delegation','t')");
 });
});

describe('Operations bound-parameter child JSON and viewer clock dedupe',()=>{
 const child=(table:string,alias:string)=>`(SELECT to_jsonb(${alias}) FROM ${table} ${alias} WHERE ${alias}.id=? AND ${alias}.company_id=?)`;
 test('the TS bound child projection is retired and the native reference image owns both sites byte-identically',()=>{
  const delegation=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-delegation-source.ts',import.meta.url),'utf8');
  expect(delegation).not.toContain('operationsChildJsonByBoundId');
  expect(delegation).not.toContain('childJsonSql');
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain(child('routine_templates','t'));
  expect(native).toContain(child('routine_schedules','s'));
 });
 test('the routine reference image is owner-planned and keeps no local literal',()=>{
  const src=readFileSync(new URL('../../../modules/operations/server/src/adapters/work-task-purchases.ts',import.meta.url),'utf8');
  expect(src).not.toContain('operations_rd_work_task_references_image');
  expect(src).not.toContain('withWorkTaskPurchasedCommand');
  expect(src).not.toContain('operationsChildJsonByBoundId');
  expect(src).not.toContain("(SELECT to_jsonb(t) FROM routine_templates t WHERE t.id=?");
  expect(src).not.toContain("(SELECT to_jsonb(s) FROM routine_schedules s WHERE s.id=?");
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain("(SELECT to_jsonb(t) FROM routine_templates t WHERE t.id=? AND t.company_id=?)");
  expect(native).toContain("(SELECT to_jsonb(s) FROM routine_schedules s WHERE s.id=? AND s.company_id=?)");
 });
 test('the projection and attachment guards compose the canonical viewer clock and keep no local literal',()=>{
  const native=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  expect(native).toContain('SQL_WORK_PROJECTION_VIEWER_CLOCK_HEAD: &str = r#"EXISTS(WITH work_projection_viewer AS MATERIALIZED(SELECT ?::text user_id,?::text assignment_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM "#;');
  const src=readFileSync(new URL('../../../modules/operations/server/src/adapters/record-purchases.ts',import.meta.url),'utf8');
  const attachment=readFileSync(new URL('../../../modules/operations/server/src/adapters/task-attachment-purchases.ts',import.meta.url),'utf8');
  expect(src).toContain('operations_rd_work_projection_viewer_clock_head');
  expect(src).toContain('${head}${viewer} CROSS JOIN LATERAL');
  expect(attachment).not.toContain('operationsViewerClockHead(viewer)');
  expect(attachment).toContain('operations_rd_task_attachment_file_source_creator_base');
  expect(src).not.toContain('MATERIALIZED(SELECT ?::text user_id,?::text assignment_id,floor(');
  expect(attachment).not.toContain('MATERIALIZED(SELECT ?::text user_id,?::text assignment_id,floor(');
 });
});

describe('Operations read-tail r38 dedupe',()=>{
 const source=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
 const clock=`,${packageClockSql} now_ms`;
 test('actor scope input family renders every inline variant byte-identically',()=>{
  expect(operationsActorScopeInput('a.company_id','?::text branch_id','?::text department_id')).toBe('(SELECT a.company_id,?::text branch_id,?::text department_id)');
  expect(operationsActorScopeInput(`${'workspace_records.company_id'} company_id`,'workspace_records.branch_id','workspace_records.department_id',clock)).toBe(`(SELECT workspace_records.company_id company_id,workspace_records.branch_id,workspace_records.department_id,${packageClockSql} now_ms)`);
  expect(operationsActorScopeInput('?::text company_id','?::text branch_id','?::text department_id',clock)).toBe(`(SELECT ?::text company_id,?::text branch_id,?::text department_id,${packageClockSql} now_ms)`);
  for(const render of [()=>operationsActorScopeInput('a','b','c'),()=>operationsActorScopeInput('a','b','c',clock)]){let code:unknown;try{render();}catch(error){code=(error as {code?:unknown}).code;}expect(code).toBe('OPERATIONS_NATIVE_PLAN_UNAVAILABLE');}
 });
 test('actor scope existence family renders both spacing variants byte-identically',()=>{
  const scope='c.current';
  expect(operationsActorScopeInputExists(scope,'')).toBe(`SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ${scope}`);
  expect(operationsActorScopeInputExists(scope)).toBe(`SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ${scope}`);
  expect(operationsActorScopeInputExists('x').match(/SELECT /g)).toHaveLength(2);
 });
 test('the retained actor-scope readers compose the canonical clauses and keep no local literal',()=>{
  expect(source('task-attachment-purchases.ts')).toContain("nativeOperationsGuard(database,key,'work-task-file-source'");
  expect(source('task-attachment-purchases.ts')).not.toContain('operationsActorScopeInputExists(current.where)');
  expect(source('work-task-purchases.ts')).toContain('operationsActorScopeInputExists(');
  const purchases=source('record-purchases.ts');
  expect(purchases).toContain("operationsActorScopeInput('a.company_id','?::text branch_id','?::text department_id')");
  expect(purchases).toContain('operationsActorScopeInput(');
  expect(purchases).not.toContain('(SELECT a.company_id,?::text branch_id,?::text department_id)workforce_actor_scope');
  expect(purchases).not.toContain('(SELECT ?::text company_id,?::text branch_id,?::text department_id,${packageClockSql} now_ms)workforce_actor_scope');
 });
 test('active staff-level family is served by the native lane-28 owner',()=>{
 for(const name of ['staff-facts.ts','company-acceptance-facts.ts','people-level-history.ts']){
  const text=source(name);
  expect(text).not.toMatch(/SELECT |prepare\(|FROM staff_level/);
  expect(text).toContain('nativeLane28');
 }
 });
test('owner-version guard family renders all four sites byte-identically',()=>{
  expect(operationsOwnerVersionExists('operations_queue_policies',' AND status=? ')).toBe('EXISTS(SELECT 1 FROM operations_queue_policies WHERE id=? AND company_id=? AND version=? AND status=? )');
  expect(operationsOwnerVersionExists('staff_tasks',' AND state IN (?,?)','id=? AND version=?')).toBe('EXISTS(SELECT 1 FROM staff_tasks WHERE id=? AND version=? AND state IN (?,?))');
  expect(operationsOwnerVersionExists('t',' AND status=\'active\'')).toBe("EXISTS(SELECT 1 FROM t WHERE id=? AND company_id=? AND version=? AND status='active')");
  expect(operationsOwnerVersionExists('t','',undefined)).toBe('EXISTS(SELECT 1 FROM t WHERE id=? AND company_id=? AND version=?)');
  expect(operationsOwnerVersionExists('t').match(/SELECT /g)).toHaveLength(1);
  expect(source('staff-policy.ts')).toContain('operationsOwnerVersionExists(');
  for(const name of ['identity-policy-version-guard.ts','attachments-service-facts.ts','staff-tasks.ts','staff-task-read.ts'])expect(source(name)).toContain('operations_rd_guard_');
 });
 test('retirement:ts-statements stays strictly below the r38 BEFORE=125 baseline',()=>{
  const root=resolve(__dirname,'../../../modules/operations/server/src');
  let space=0;
  const walk=(dir:string)=>{
   for(const entry of readdirSync(dir,{withFileTypes:true})){
    const path=resolve(dir,entry.name);
    if(entry.isDirectory())walk(path);
    else if(entry.name.endsWith('.ts'))space+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
   }
  };
  walk(root);
  // r39 retired both task-image reads and deduped the purchased actor-scope
  // clock probe; the r38 BEFORE=125 baseline itself is unchanged.
  expect(space).toBeLessThanOrEqual(114);
  expect(space).toBeLessThan(125);
 });
});

describe('Operations read-tail r39 retirement',()=>{
  const source=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  test('purchased actor-scope clock probe renders both readers byte-identically',async()=>{
    const where='<WHERE>';
    const purchased=` AND ${purchasedCapabilityPredicate('workforce_actor_scope.company_id','work.actions','history','workforce_actor_scope.now_ms')}`;
    const feature=` AND ${scheduledFeaturePredicate('workforce_actor_scope.company_id','operations')}`;
    expect(await operationsPurchasedActorScopeClockExists('workspace_records.company_id company_id','workspace_records.branch_id','workspace_records.department_id',where)).toBe(`EXISTS(SELECT 1 FROM(SELECT workspace_records.company_id company_id,workspace_records.branch_id,workspace_records.department_id,${packageClockSql} now_ms)workforce_actor_scope WHERE ${where}${purchased}${feature})`);
    expect(await operationsPurchasedActorScopeClockExists('?::text company_id','?::text branch_id','?::text department_id',where)).toBe(`EXISTS(SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id,${packageClockSql} now_ms)workforce_actor_scope WHERE ${where}${purchased}${feature})`);
    await expect(operationsPurchasedActorScopeClockExists('a','b','c',where)).rejects.toMatchObject({code:'OPERATIONS_NATIVE_PLAN_UNAVAILABLE'});
  });
  test('the record-workspace guard composes the canonical probe and keeps no local literal',()=>{
    const records=source('record-purchases.ts');
    expect(records).toContain("operationsPurchasedActorScopeClockExists('workspace_records.company_id company_id',");
    expect(records).not.toContain("operationsPurchasedActorScopeClockExists('?::text company_id'");
    expect(records).not.toContain('EXISTS(SELECT 1 FROM${operationsActorScopeInput(');
    expect(records).not.toContain('${packageClockSql} now_ms');
  });
  test('task image reads retire with withWorkTaskPurchasedCommand',()=>{
    const completed=source('work-task-purchases.ts');
    expect(completed).not.toContain('operations_rd_work_task_image');
    expect(completed).not.toContain('taskImageSql');
    expect(completed).not.toContain('OPERATIONS_LOCK_WORK_TASK_PURCHASE_SOURCES');
    expect(completed).not.toContain('withWorkTaskPurchasedCommand');
  });
  test('retirement:ts-statements stays strictly below the r39 BEFORE=117 baseline',()=>{
    const root=resolve(__dirname,'../../../modules/operations/server/src');
    let space=0;
    const walk=(dir:string)=>{
     for(const entry of readdirSync(dir,{withFileTypes:true})){
      const path=resolve(dir,entry.name);
      if(entry.isDirectory())walk(path);
      else if(entry.name.endsWith('.ts'))space+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
     }
    };
    walk(root);
    // r40 deduped the overdue-alert and count-projection families; the r39
    // BEFORE=117 baseline itself is unchanged.
    expect(space).toBeLessThanOrEqual(111);
    expect(space).toBeLessThan(117);
  });
});

describe('Operations read-tail r40 retirement',()=>{
  const source=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  test('overdue-alert bytes are fenced in the native Rust successor',()=>{
    const rust=source('native_operations_read_sql.rs');
    expect(rust).toContain('pub const RD_EXEC_METRIC_OPERATIONS_ESCALATIONS_STATUS_BSCOPE');
    expect(rust).toContain('operations_rd_exec_metric_operations_escalations_status_bscope');
    expect(rust).toContain('FROM staff_notifications) n');
    expect(rust).toContain("n.record_type='staff_task_alert'");
    expect(rust).toContain("n.id LIKE 'staff-task-alert-overdue-%'");
  });
  test('the evidence reader keeps no local overdue literal',()=>{
    const evidence=source('executive-main-evidence-sources.ts');
    expect(evidence).not.toContain('operationsOverdueAlertSql');
    expect(evidence).not.toContain('(SELECT min(n.created_at) FROM (');
  });
  test('the three count projections compose one canonical builder',()=>{
    const metric=source('executive-metric-projections.ts');
    expect(metric).not.toContain('countProjectionSql');
    expect(metric).toContain('operations_rd_exec_metric_my_tasks_frag');
    expect(metric).not.toContain('SELECT t.state label,count(*)::text value FROM staff_tasks t WHERE');
    expect(metric).not.toContain("SELECT 'Published' label,count(*)::text value FROM routine_templates t WHERE");
  });
  test('retirement:ts-statements stays strictly below the r40 BEFORE=114 baseline',()=>{
    const root=resolve(__dirname,'../../../modules/operations/server/src');
    let space=0;
    const walk=(dir:string)=>{
      for(const entry of readdirSync(dir,{withFileTypes:true})){
        const path=resolve(dir,entry.name);
        if(entry.isDirectory())walk(path);
        else if(entry.name.endsWith('.ts'))space+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
      }
    };
    walk(root);
    // r41 deduped the active-delegation deadline UNION family; the r40
    // BEFORE=114 baseline itself is unchanged.
    expect(space).toBeLessThanOrEqual(110);
    expect(space).toBeLessThan(114);
  });
});

describe('Operations read-tail r41 retirement',()=>{
  const source=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  const branch=(column:string)=>`SELECT ${column} FROM staff_task_delegations WHERE status='active'`;
  test('the two cache-fence deadline branches are owned byte-identically by the native fence',()=>{
    const fence=readFileSync(new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs',import.meta.url),'utf8');
    expect(fence).toContain(`${branch('starts_at')} UNION ALL ${branch('expires_at')}`);
    expect(fence).toContain("SELECT starts_at FROM staff_task_delegations WHERE status='active' UNION ALL SELECT expires_at FROM staff_task_delegations WHERE status='active'");
  });
  test('the TS deadline helper is retired',()=>{
    expect(() => source('work-cache-deadlines.ts')).toThrow();
  });
  test('LOCK TABLE and the r29-r40 helpers remain untouched',()=>{
    expect(source('work-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_WORK_SETTLEMENT_SOURCES');
    expect(source('project-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES');
  });
  test('retirement:ts-statements stays strictly below the r41 BEFORE=111 baseline',()=>{
    const root=resolve(__dirname,'../../../modules/operations/server/src');
    let space=0;
    const walk=(dir:string)=>{
      for(const entry of readdirSync(dir,{withFileTypes:true})){
        const path=resolve(dir,entry.name);
        if(entry.isDirectory())walk(path);
        else if(entry.name.endsWith('.ts'))space+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
      }
    };
    walk(root);
    // r42 deduped the social task-origin EXISTS family and r43 deduped the
    // command-receipt version guard; the r41 BEFORE=110 baseline is unchanged.
    expect(space).toBe(0);
    expect(space).toBeLessThan(110);
  });
});

describe('Operations read-tail r42 retirement',()=>{
  const source=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  const probe=(alias:string,task:string)=>`EXISTS(SELECT 1 FROM (${collaborationProjectionSources.social_task_origins}) ${alias} WHERE ${alias}.task_id=${task})`;
  test('the handover social task-origin probe renders byte-identically',()=>{
    expect(operationsSocialTaskOriginExists('ho','ht.id')).toBe(probe('ho','ht.id'));
    // Cohort `ox` origin bytes are fenced in the Rust successor.
    const rust=source('native_operations_read_sql.rs');
    expect(rust).toContain('FROM social_task_origins) ox WHERE ox.task_id=t.id');
  });
  test('the family keeps one canonical literal and no local SELECT at its call sites',()=>{
    const handover=source('handover-policy.ts');
    const rust=source('native_operations_read_sql.rs');
    expect(rust).toContain('FROM social_task_origins) ox WHERE ox.task_id=t.id');
    expect(handover).toContain("operationsSocialTaskOriginExists('ho','ht.id')");
    expect(handover).not.toContain('social_task_origins}) ho WHERE');
    expect(source('social-task-origin-exists.ts').match(/SELECT /g) ?? []).toHaveLength(0);
    expect(source('social-task-origin-exists.ts')).toContain('operationsProjectSourceExists(');
  });
  test('LOCK TABLE and the r29-r41 helpers remain untouched',()=>{
    expect(source('work-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_WORK_SETTLEMENT_SOURCES');
    expect(source('project-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES');
    expect(() => source('work-cache-deadlines.ts')).toThrow();
  });
  test('retirement:ts-statements stays strictly below the r42 BEFORE=110 baseline',()=>{
    const root=resolve(__dirname,'../../../modules/operations/server/src');
    let space=0;
    const walk=(dir:string)=>{
      for(const entry of readdirSync(dir,{withFileTypes:true})){
        const path=resolve(dir,entry.name);
        if(entry.isDirectory())walk(path);
        else if(entry.name.endsWith('.ts'))space+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
      }
    };
    walk(root);
    expect(space).toBe(0);
    expect(space).toBeLessThan(110);
  });
});

describe('Operations read-tail r43 retirement',()=>{
  const source=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  test('the family keeps one canonical literal and no local SELECT at its call sites',()=>{
    const obligations=source('work-package-obligations.ts'),native=source('native_operations_read_sql.rs');
    expect(obligations).toContain('operations_rd_work_operations_package_obligations');
    expect(obligations).not.toContain('operationsReceiptVersionExists(');
    expect(obligations).not.toContain('SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=t.id');
    expect(obligations).not.toContain("SELECT 1 FROM command_receipts receipt WHERE receipt.operation='routine.schedule.end'");
    expect(native).toContain(`receipt.record_id=t.id AND receipt.operation IN ('task.complete','task.approve','task.cancel')`);
    expect(native).toContain("receipt.operation='routine.schedule.end' AND receipt.record_id=s.id");
    expect(readdirSync(resolve(__dirname,'../../../modules/operations/server/src/adapters'))).not.toContain('operations-receipt-version-exists.ts');
  });
  test('LOCK TABLE and the r29-r42 helpers remain untouched',()=>{
    expect(source('work-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_WORK_SETTLEMENT_SOURCES');
    expect(source('project-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES');
    expect(source('work-package-obligations.ts')).toContain("nativeOperationsLock('operations_lock_command_receipts'");
    expect(source('work-package-obligations.ts')).not.toContain('OPERATIONS_LOCK_COMMAND_RECEIPTS');
    expect(source('social-task-origin-exists.ts')).toContain('operationsSocialTaskOriginExists');
  });
  test('retirement:ts-statements stays strictly below the r43 BEFORE=109 baseline',()=>{
    const root=resolve(__dirname,'../../../modules/operations/server/src');
    let space=0;
    const walk=(dir:string)=>{
      for(const entry of readdirSync(dir,{withFileTypes:true})){
        const path=resolve(dir,entry.name);
        if(entry.isDirectory())walk(path);
        else if(entry.name.endsWith('.ts'))space+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
      }
    };
    walk(root);
    expect(space).toBe(0);
    expect(space).toBeLessThan(109);
  });
});

describe('Operations read-tail r44 retirement',()=>{
  const source=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  const exists=(alias:string,id:string,tail:string)=>`EXISTS(SELECT 1 FROM staff_tasks ${alias} WHERE ${alias}.id=${id} AND ${tail})`;
  test('the project workspace guard is byte-identical in the Rust kind',()=>{
    const rust=source('native_operations_read_sql.rs');
    expect(rust).toContain(exists('work_record_project','workspace_records.id','work_record_project.company_id=workspace_records.company_id AND work_record_project.project_id IS NOT NULL'));
    expect(rust).toContain("EXISTS(SELECT 1 FROM staff_tasks work_record_project WHERE work_record_project.id=workspace_records.id AND work_record_project.company_id=workspace_records.company_id AND work_record_project.project_id IS NOT NULL)");
    expect(rust).toContain('operations_rd_work_record_project_exists_records');
  });
  test('the family fetches the Rust kind and keeps no local SELECT at its call sites',()=>{
    const records=source('record-purchases.ts');
    expect(records).toContain("nativeOperationsReadSql('operations_rd_work_record_project_exists_records')");
    expect(records.match(/operationsStaffTaskExists\(/g) ?? []).toHaveLength(0);
    expect(records).not.toContain('EXISTS(SELECT 1 FROM staff_tasks work_record_project WHERE');
    expect(records).not.toContain('EXISTS(SELECT 1 FROM staff_tasks work_record_task WHERE');
    expect(records).not.toContain('operations_rd_record_work_probe_notask_base');
    expect(()=>source('operations-staff-task-exists.ts')).toThrow();
    expect(()=>source('read-tail-r53-sources.ts')).toThrow();
  });
  test('LOCK TABLE and the r29-r43 helpers remain untouched',()=>{
    expect(source('work-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_WORK_SETTLEMENT_SOURCES');
    expect(source('project-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES');
    expect(source('work-package-obligations.ts')).toContain("nativeOperationsLock('operations_lock_command_receipts'");
    expect(source('social-task-origin-exists.ts')).toContain('operationsSocialTaskOriginExists');
    expect(() => source('work-cache-deadlines.ts')).toThrow();
  });
  test('retirement:ts-statements stays strictly below the r44 BEFORE=108 baseline',()=>{
    const root=resolve(__dirname,'../../../modules/operations/server/src');
    let space=0;
    const walk=(dir:string)=>{
      for(const entry of readdirSync(dir,{withFileTypes:true})){
        const path=resolve(dir,entry.name);
        if(entry.isDirectory())walk(path);
        else if(entry.name.endsWith('.ts'))space+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
      }
    };
    walk(root);
    expect(space).toBe(0);
    expect(space).toBeLessThan(108);
  });
});

describe('Operations read-tail r45 retirement',()=>{
  const source=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  const probe=(source:string,alias:string,predicate:string)=>`EXISTS(SELECT 1 FROM (${source}) ${alias} WHERE ${predicate})`;
  const ownerPredicate=`sp.id=t.project_id AND sp.company_id=t.company_id
      AND iam_same_person(sp.owner_user_id,?,t.company_id)`;
  const memberPredicate='pm.project_id=t.project_id AND pm.user_id=?';
  test('the project-owner and project-member probes render byte-identically',()=>{
    expect(operationsProjectSourceExists('§staff_projects','sp',ownerPredicate)).toBe(probe('§staff_projects','sp',ownerPredicate));
    expect(operationsProjectSourceExists('§staff_project_members','pm',memberPredicate)).toBe("EXISTS(SELECT 1 FROM (§staff_project_members) pm WHERE pm.project_id=t.project_id AND pm.user_id=?)");
    expect(operationsProjectSourceExists('§staff_projects','sp',ownerPredicate)).toBe("EXISTS(SELECT 1 FROM (§staff_projects) sp WHERE sp.id=t.project_id AND sp.company_id=t.company_id\n      AND iam_same_person(sp.owner_user_id,?,t.company_id))");
    expect(operationsProjectSourceExists('s','a','p').match(/SELECT /g)).toHaveLength(1);
  });
  test('the family keeps one canonical literal and no local SELECT at its call sites',()=>{
    // Cohort project-source bytes are fenced in the Rust successor.
    const rust=source('native_operations_read_sql.rs');
    expect(rust).toContain('FROM staff_projects) sp WHERE sp.id=t.project_id AND sp.company_id=t.company_id');
    expect(rust).toContain('FROM staff_project_members) pm WHERE pm.project_id=t.project_id AND pm.user_id=?');
    expect(source('project-source-exists.ts').match(/SELECT /g) ?? []).toHaveLength(0);
    // The canonical EXISTS head is planned by the native caller-unit
    // fragment contract; no SELECT literal remains in the r55 bridge.
    expect(source('read-tail-r55-sources.ts').match(/SELECT 1 FROM /g) ?? []).toHaveLength(0);
    expect(source('operations-caller-unit-plans.json')).toContain('"operations_fragment_exists_head": "EXISTS(SELECT 1 FROM "');
  });
  test('LOCK TABLE and the r29-r44 helpers remain untouched',()=>{
    expect(source('work-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_WORK_SETTLEMENT_SOURCES');
    expect(source('project-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES');
    expect(source('work-package-obligations.ts')).toContain("nativeOperationsLock('operations_lock_command_receipts'");
    expect(source('social-task-origin-exists.ts')).toContain('operationsSocialTaskOriginExists');
    expect(() => source('work-cache-deadlines.ts')).toThrow();
    expect(()=>source('operations-staff-task-exists.ts')).toThrow();
    expect(()=>source('read-tail-r53-sources.ts')).toThrow();
  });
  test('retirement:ts-statements stays strictly below the r45 BEFORE=107 baseline',()=>{
    const root=resolve(__dirname,'../../../modules/operations/server/src');
    let space=0;
    const walk=(dir:string)=>{
      for(const entry of readdirSync(dir,{withFileTypes:true})){
        const path=resolve(dir,entry.name);
        if(entry.isDirectory())walk(path);
        else if(entry.name.endsWith('.ts'))space+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
      }
    };
    walk(root);
    expect(space).toBe(0);
    expect(space).toBeLessThan(107);
  });
});

describe('Operations read-tail r46 retirement',()=>{
  const source=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  test('the alias-qualified select-all head is Rust-owned',()=>{
    const listRs=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_routines_read/postgres.rs',import.meta.url),'utf8');
    expect(listRs).toContain('SELECT t.* FROM routine_templates t WHERE t.company_id=$1');
    expect(()=>source('operations-alias-select-all.ts')).toThrow();
  });
  test('the exception candidate read is native and the retained metric renderer delegates',()=>{
    const ops=source('operations-exceptions.ts'),metric=source('executive-metric-projections.ts');
    expect(ops).toContain('nativeLane28ExceptionCandidates(');
    expect(ops).not.toContain('operationsAliasSelectAll(');
    expect(metric).not.toContain('operationsAliasSelectAll(');
    expect(ops).not.toContain('SELECT e.* FROM operations_exceptions e WHERE ${scope}');
    expect(metric).not.toContain('SELECT t.* FROM staff_tasks t WHERE ${visibility.sql}');
    expect(()=>source('operations-alias-select-all.ts')).toThrow();
  });
  test('LOCK TABLE and the r29-r45 helpers remain untouched',()=>{
    expect(source('work-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_WORK_SETTLEMENT_SOURCES');
    expect(source('project-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES');
    expect(source('work-package-obligations.ts')).toContain("nativeOperationsLock('operations_lock_command_receipts'");
    expect(source('social-task-origin-exists.ts')).toContain('operationsSocialTaskOriginExists');
    expect(()=>source('operations-staff-task-exists.ts')).toThrow();
    expect(()=>source('read-tail-r53-sources.ts')).toThrow();
    expect(source('project-source-exists.ts')).toContain('operationsProjectSourceExists');
    expect(() => source('work-cache-deadlines.ts')).toThrow();
  });
  test('retirement:ts-statements stays strictly below the r46 BEFORE=106 baseline',()=>{
    const root=resolve(__dirname,'../../../modules/operations/server/src');
    let space=0;
    const walk=(dir:string)=>{
      for(const entry of readdirSync(dir,{withFileTypes:true})){
        const path=resolve(dir,entry.name);
        if(entry.isDirectory())walk(path);
        else if(entry.name.endsWith('.ts'))space+=(readFileSync(path,'utf8').match(/SELECT /g)??[]).length;
      }
    };
    walk(root);
    expect(space).toBe(0);
    expect(space).toBeLessThan(106);
  });
});
