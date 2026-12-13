import {describe,it,expect,vi} from 'vitest';
import {existsSync,readFileSync,readdirSync} from 'node:fs';
vi.mock('next/headers',()=>({headers:async()=>new Headers()}));
vi.mock('server-only',()=>({}));
vi.mock('@erpx/operations-server/adapters/record-purchases',()=>({
  workMetricHistoryAccess:vi.fn(async()=>({'my-tasks':true,'open-operations-exceptions':true,'exception-resolution-time':true,'operations-escalations':true,routines:true})),
  workTaskProjectionReadScope:vi.fn(async()=>({where:'TRUE',args:[]})),
}));
vi.mock('@erpx/operations-server/public/evaluation-source-policy',()=>({
  evaluationOrdinaryTaskReadScope:vi.fn(async()=>({where:'TRUE',args:[]})),
}));
vi.mock('@erpx/projects-server/public/people-evaluation-facts',()=>({
  peopleEvaluationProjectTaskReadScope:vi.fn(async()=>({where:'TRUE',args:[]})),
}));
import {
  nativeOperationsLock,
  OPERATIONS_LOCK_PROJECT_TASK_SOURCE,
  OPERATIONS_WRITE_STAFF_TASK_VERSION_STEP,
  nativeOperationsWrite,
} from '../../../modules/operations/server/src/adapters/native-operations-plan';
import {nativeWorkforceActorScopeExists,nativeWorkforceActorScopeFeatureExists} from '../../../modules/operations/server/src/adapters/workforce-actor-scope-source';
import {
  createNativeOperationsClient,
  nativeOperationsConfiguration,
  NativeOperationsError,
  type NativeOperationsPageContext,
} from '../../../modules/operations/ui/src/adapters/server/native-operations';
import {nativeOperationsAvailable} from '../../../platform/workplace/src/lib/native-operations';
import {workTaskProjectionReadScope} from '@erpx/operations-server/adapters/record-purchases';
import {readExecutiveMetricProjection} from '../../../modules/operations/server/src/adapters/executive-metric-projections';
import {executiveMainEvidenceSources} from '../../../modules/operations/server/src/adapters/executive-main-evidence-sources';
import {evaluationOrdinaryTaskReadScope} from '@erpx/operations-server/public/evaluation-source-policy';
import {peopleEvaluationProjectTaskReadScope} from '@erpx/projects-server/public/people-evaluation-facts';
import {peopleEvaluationTaskSourceImage,peopleEvaluationStaffWorkFacts} from '../../../modules/operations/server/src/adapters/people-evaluation-work-facts';

const config=(overrides:Record<string,unknown>={})=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44993',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  ...overrides,
});
const incoming=(overrides:Record<string,string>={})=>new Headers({
  host:'acme.example.com',
  cookie:'__Host-erpx-product=session',
  ...overrides,
});
const actor:NativeOperationsPageContext={
  userId:'user',holdingId:'h001',holdingSlug:'acme',companyId:'company',
  branchId:'branch',departmentId:null,assignmentId:'assignment',role:'owner',
  assignmentScope:'branch',scope:{kind:'branch',branchSlug:'north'},
  authority:{revision:7,assignmentVersion:3},modules:['operations'],
  iam:{permissions:['records.read','records.write','records.review']},
};
const context={userId:'user',holdingId:'h001',companyId:'company',branchId:'branch',
  departmentId:null,branchSlug:'north',departmentSlug:null,assignmentId:'assignment',
  assignmentVersion:3,revision:7,role:'owner',assignmentScopeKind:'branch',
  modules:['operations'],permissions:['records.read','records.write','records.review'],
  expiresAt:9_007_199_254_740_991};
const source={kind:'staff_task',id:'task-open',version:1,title:'Current task',href:'/tasks/task-open',
  label:'Task · Current task',companyId:'company',branchId:'branch',departmentId:null,status:'open'};
const exception={id:'exception-open',company_id:'company',branch_id:'branch',department_id:null,
  area:'service',source_kind:'staff_task',source_id:'task-open',source_version:1,
  source_reference_json:'{"kind":"staff_task","id":"task-open"}',policy_id:'policy-service',
  policy_snapshot_json:'{"id":"policy-service"}',title:'Open task',issue:'Synthetic issue',
  priority:'normal',status:'open',owner_id:'owner',escalation_owner_id:null,resolution:null,
  resolved_by:null,reviewed_by:null,version:1,created_by:'maker',created_at:0,updated_at:10,
  due_at:100,source};
const policy={id:'policy-service',company_id:'company',area:'service',name:'Service queue',
  revision:1,source_kinds_json:'["staff_task"]',target_minutes:60,status:'published',
  created_by:'maker',reviewed_by:'reviewer',version:2,created_at:0,updated_at:1};
const workspace={exceptions:[exception],policies:[policy],
  people:[{id:'owner',name:'Synthetic Owner'}],actorId:'user',canWrite:true,canReview:true,
  summary:{active:1,awaitingReview:0,escalated:0,overdue:1,byArea:{service:1}}};
const event={id:'event-open',exception_id:'exception-open',version:1,action:'open',
  actor_id:'maker',reason:'Synthetic issue',status:'open',details_json:'{}',created_at:0};
const detail={...workspace,row:exception,history:[event]};
const readInput={holdingSlug:'acme',branchSlug:'north',expected:{companyId:'company',
  assignmentId:'assignment',revision:7,assignmentVersion:3}};
const commandKey='command-key-01';
const openBody=JSON.stringify({entity:'exception',source:{kind:'staff_task',id:'task-open',version:1},
  policyId:'policy-service',policyVersion:2,title:'Open task',issue:'Synthetic issue',
  priority:'normal',ownerId:'owner'});
const changeBody=JSON.stringify({entity:'exception',id:'exception-open',action:'acknowledge',
  expectedVersion:1,reason:'Reviewed actual source'});
const draftBody=JSON.stringify({entity:'policy',area:'service',name:'Service queue',
  targetMinutes:60,sourceKinds:['staff_task']});
const reviewBody=JSON.stringify({entity:'policy',id:'policy-service',action:'publish',
  expectedVersion:2,reason:'Independent policy review'});
const ok=(value:unknown)=>new Response(JSON.stringify(value),{status:200,headers:{'content-type':'application/json'}});
const failed=(status:number,code:string)=>new Response(JSON.stringify({error:{code,message:'Synthetic failure'}}),{status,headers:{'content-type':'application/json'}});

describe('native Operations queue transport',()=>{
 it('forwards the registered Holding, session and current CAS to the workspace read',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:workspace,context}));
  const client=createNativeOperationsClient(JSON.parse(config()),transport);
  const result=await client.workspace(incoming(),actor,readInput);
  expect(result.exceptions[0]).toMatchObject({id:'exception-open',source:{label:'Task · Current task'}});
  expect(result.summary.overdue).toBe(1);
  const [method,url,requestHeaders,body]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/operations');
  expect(requestHeaders.get('cookie')).toBe('__Host-erpx-product=session');
  expect(requestHeaders.get('x-erpx-workspace-branch')).toBe('north');
  expect(requestHeaders.get('x-erpx-context-company')).toBe('company');
  expect(requestHeaders.get('x-erpx-context-assignment')).toBe('assignment');
  expect(requestHeaders.get('x-erpx-context-revision')).toBe('7');
  expect(requestHeaders.get('x-erpx-context-assignment-version')).toBe('3');
  expect(body).toBeUndefined();
 });

 it('reads detail by id and preserves the exact owner event history',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:detail,context}));
  const client=createNativeOperationsClient(JSON.parse(config()),transport);
  const result=await client.detail(incoming(),actor,{...readInput,id:'exception-open'});
  expect(result.row.id).toBe('exception-open');
  expect(result.history).toEqual([event]);
  const [,url]=transport.mock.calls[0];
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/operations?id=exception-open');
 });

 it('fails closed when the selected authority is absent or the response context changed',async()=>{
  const absent=vi.fn().mockResolvedValue(ok({data:workspace,context}));
  const client=createNativeOperationsClient(JSON.parse(config()),absent);
  await expect(client.workspace(incoming(),{...actor,authority:undefined},readInput)).rejects.toMatchObject({code:'NATIVE_OPERATIONS_CONTEXT_CHANGED'});
  expect(absent).not.toHaveBeenCalled();
  const changed=vi.fn().mockResolvedValue(ok({data:workspace,context:{...context,revision:8}}));
  const changedClient=createNativeOperationsClient(JSON.parse(config()),changed);
  await expect(changedClient.workspace(incoming(),actor,readInput)).rejects.toMatchObject({code:'NATIVE_OPERATIONS_CONTEXT_CHANGED'});
 });

 it('rejects foreign source labels, unknown contexts and malformed workspaces',async()=>{
  const foreign={...exception,source:{...source,companyId:'other'}};
  const transport=vi.fn()
    .mockResolvedValueOnce(ok({data:{...workspace,exceptions:[foreign]},context}))
    .mockResolvedValueOnce(ok({data:workspace,context:{...context,companyId:'other'}}))
    .mockResolvedValueOnce(ok({data:{...workspace,exceptions:[{...exception,extra:true}]},context}));
  const client=createNativeOperationsClient(JSON.parse(config()),transport);
  for(let index=0;index<3;index++)await expect(client.workspace(incoming(),actor,readInput)).rejects.toBeInstanceOf(NativeOperationsError);
 });

 it('maps bounded owner errors without falling back',async()=>{
  const transport=vi.fn().mockResolvedValue(failed(409,'OPERATIONS_STATE_CHANGED'));
  const client=createNativeOperationsClient(JSON.parse(config()),transport);
  await expect(client.workspace(incoming(),actor,readInput)).rejects.toMatchObject({
    code:'OPERATIONS_STATE_CHANGED',status:409,message:'Synthetic failure',
  });
 });

 it('forwards a command POST with the idempotency key, body and current CAS headers',async()=>{
  const receipt={id:`operations-exception-${commandKey}`,status:'open',version:1};
  const transport=vi.fn().mockResolvedValue(ok({data:receipt,context}));
  const client=createNativeOperationsClient(JSON.parse(config()),transport);
  const result=await client.command(incoming(),actor,readInput,openBody,commandKey);
  expect(result).toEqual(receipt);
  const [method,url,requestHeaders,body]=transport.mock.calls[0];
  expect(method).toBe('POST');
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/operations');
  expect(body).toBe(openBody);
  expect(requestHeaders.get('content-type')).toBe('application/json');
  expect(requestHeaders.get('idempotency-key')).toBe(commandKey);
  expect(requestHeaders.get('cookie')).toBe('__Host-erpx-product=session');
  expect(requestHeaders.get('x-erpx-context-company')).toBe('company');
  expect(requestHeaders.get('x-erpx-context-revision')).toBe('7');
 });

 it('validates change and policy receipts against the exact action, id and next version',async()=>{
  const changeReceipt={id:'exception-open',status:'acknowledged',version:2};
  const change=vi.fn().mockResolvedValue(ok({data:changeReceipt,context}));
  const client=createNativeOperationsClient(JSON.parse(config()),change);
  await expect(client.command(incoming(),actor,readInput,changeBody,commandKey)).resolves.toEqual(changeReceipt);
  const draftReceipt={id:`queue-policy-${commandKey}`,status:'draft',version:1};
  const draft=vi.fn().mockResolvedValue(ok({data:draftReceipt,context}));
  await expect(createNativeOperationsClient(JSON.parse(config()),draft)
    .command(incoming(),actor,readInput,draftBody,commandKey)).resolves.toEqual(draftReceipt);
  const reviewReceipt={id:'policy-service',status:'published',version:3};
  const review=vi.fn().mockResolvedValue(ok({data:reviewReceipt,context}));
  await expect(createNativeOperationsClient(JSON.parse(config()),review)
    .command(incoming(),actor,readInput,reviewBody,commandKey)).resolves.toEqual(reviewReceipt);
  const wrong=vi.fn().mockResolvedValue(ok({data:{...changeReceipt,status:'closed'},context}));
  await expect(createNativeOperationsClient(JSON.parse(config()),wrong)
    .command(incoming(),actor,readInput,changeBody,commandKey)).rejects.toMatchObject({code:'NATIVE_OPERATIONS_RESPONSE_INVALID'});
  const cursor=vi.fn().mockResolvedValue(ok({data:{...changeReceipt,version:3},context}));
  await expect(createNativeOperationsClient(JSON.parse(config()),cursor)
    .command(incoming(),actor,readInput,changeBody,commandKey)).rejects.toMatchObject({code:'NATIVE_OPERATIONS_RESPONSE_INVALID'});
 });

 it('rejects invalid commands and changed context before transport',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:{id:'x',status:'open',version:1},context}));
  const client=createNativeOperationsClient(JSON.parse(config()),transport);
  await expect(client.command(incoming(),actor,readInput,'{"entity":"exception"}',commandKey))
    .rejects.toMatchObject({code:'NATIVE_OPERATIONS_REQUEST_INVALID'});
  await expect(client.command(incoming(),actor,readInput,openBody,'short'))
    .rejects.toMatchObject({code:'NATIVE_OPERATIONS_REQUEST_INVALID'});
  await expect(client.command(incoming(),{...actor,authority:undefined},readInput,openBody,commandKey))
    .rejects.toMatchObject({code:'NATIVE_OPERATIONS_CONTEXT_CHANGED'});
  await expect(client.command(incoming(),{...actor,iam:undefined},readInput,openBody,commandKey))
    .rejects.toMatchObject({code:'NATIVE_OPERATIONS_CONTEXT_CHANGED'});
  expect(transport).not.toHaveBeenCalled();
 });

 it('maps command conflicts without a TypeScript fallback',async()=>{
  const transport=vi.fn().mockResolvedValue(failed(409,'OPERATIONS_STATE_CHANGED'));
  const client=createNativeOperationsClient(JSON.parse(config()),transport);
  await expect(client.command(incoming(),actor,readInput,changeBody,commandKey))
    .rejects.toMatchObject({code:'OPERATIONS_STATE_CHANGED',status:409});
 });

 it('keeps the Next reader fail-closed unless the native configuration is present',()=>{
  const previous=process.env.ERPX_NATIVE_OPERATIONS_CONFIG;
  delete process.env.ERPX_NATIVE_OPERATIONS_CONFIG;
  expect(nativeOperationsAvailable()).toBe(false);
  process.env.ERPX_NATIVE_OPERATIONS_CONFIG=config();
  expect(nativeOperationsAvailable()).toBe(true);
  if(previous===undefined)delete process.env.ERPX_NATIVE_OPERATIONS_CONFIG;
  else process.env.ERPX_NATIVE_OPERATIONS_CONFIG=previous;
 });

 it('rejects configuration that can escape the registered Holding origin',()=>{
  for(const raw of [
    config({privateBaseUrl:'http://127.0.0.1:3100'}),
    config({privateBaseUrl:'http://10.0.0.1:44993'}),
    config({holdings:[{origin:'http://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]}),
    config({holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'},{origin:'https://acme.example.com',holdingSlug:'other',holdingId:'h002'}]}),
    config({timeoutMs:100}),
  ]) {
    expect(()=>createNativeOperationsClient(JSON.parse(raw))).toThrowError(NativeOperationsError);
  }
  for(const raw of ['not-json',JSON.stringify({privateBaseUrl:'http://127.0.0.1:44993'})])
    expect(()=>nativeOperationsConfiguration(raw)).toThrowError(NativeOperationsError);
 });
});

describe('native Operations fixed task-source read plans',()=>{
  const adapter=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  it('retires the record-purchases task-project TypeScript literal',()=>{
    const source=adapter('record-purchases.ts');
    expect(source).not.toContain('SELECT project_id FROM staff_tasks WHERE id=? AND company_id=?');
    expect(source).not.toContain('operations_rd_record_task_project');
  });
  it('retires the work-task-purchases task-source TypeScript literal',()=>{
    const source=adapter('work-task-purchases.ts');
    expect(source).not.toContain('SELECT id,company_id,branch_id,department_id,creator_user_id,assignee_user_id,project_id,template_id,schedule_id,state,version FROM staff_tasks WHERE id=? AND company_id=?');
    expect(source).toContain('operations_rd_work_task_source');
  });
  it('registers both fixed-source reads in the native allow-list',()=>{
    const source=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
    expect(source).toContain('operations_rd_record_task_project');
    expect(source).toContain('operations_rd_work_task_source');
    expect(source).toContain('READ_RECORD_TASK_PROJECT,');
    expect(source).toContain('READ_WORK_TASK_SOURCE,');
  });
});

describe('native Operations task attachment assignee read plan',()=>{
  const adapter=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  it('retires the task-attachment-purchases assignee TypeScript literal',()=>{
    const source=adapter('task-attachment-purchases.ts');
    expect(source).not.toContain('SELECT iam_same_person(?,?,?) assigned');
    expect(source).toContain('operations_rd_task_attachment_assignee');
  });
  it('registers the assignee read in the native allow-list',()=>{
    const source=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
    expect(source).toContain('operations_rd_task_attachment_assignee');
    expect(source).toContain('READ_TASK_ATTACHMENT_ASSIGNEE,');
  });
});

describe('native Operations work task alert source read plan',()=>{
  it('registers the work task alert source read in the native allow-list',()=>{
    const source=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
    expect(source).toContain('operations_rd_work_task_alert_source');
    expect(source).toContain('READ_WORK_TASK_ALERT_SOURCE,');
  });
  it('registers the two-marker recipient frag2 template and dispatch gates',()=>{
    const source=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
    expect(source).toContain('operations_rd_work_task_alert_recipient_frag2');
    expect(source).toContain('READ_WORK_TASK_ALERT_RECIPIENT_FRAG2,');
    expect(source).toContain('bind_count: 3');
    expect(source.split('__ERPX_PREFIX_FRAGMENT__').length-1).toBeGreaterThanOrEqual(2);
    expect(source).toContain('assembled_fragment2_read');
  });
  it('deletes the TypeScript alert fallback with no package export or TS reference',()=>{
    const root=new URL('../../../modules/operations/server/src/',import.meta.url);
    const at=(rel:string)=>new URL(rel,root);
    expect(existsSync(at('adapters/work-task-alert-purchases.ts'))).toBe(false);
    expect(existsSync(at('public/work-task-alert-purchases.ts'))).toBe(false);
    const walk=(dir:URL):string[]=>readdirSync(dir,{withFileTypes:true}).flatMap(entry=>{
      const path=new URL(entry.name,dir.href.endsWith('/')?dir.href:`${dir.href}/`);
      return entry.isDirectory()?walk(path):entry.name.endsWith('.ts')?[readFileSync(path,'utf8')]:[];
    });
    for(const source of walk(root)) expect(source).not.toContain('work-task-alert-purchases');
    const pkg=readFileSync(new URL('../../../modules/operations/server/package.json',import.meta.url),'utf8');
    expect(pkg).not.toContain('work-task-alert-purchases');
    const fixture=readFileSync(new URL('../../../tests/support/operations/staff-task-alert-fixture.ts',import.meta.url),'utf8');
    expect(fixture).toContain('staff_task_alert_worker_fixture');
    expect(fixture).not.toContain('work-task-alert-purchases');
    const jobs=readFileSync(new URL('../../../platform/runtime/server/src/adapters/runtime/jobs.ts',import.meta.url),'utf8');
    expect(jobs).toContain('staff_task_alert_worker');
    expect(jobs).not.toContain('work-task-alert-purchases');
  });
  it('rewires the staff-task-alert fixture to the native worker with no TS alert symbols',()=>{
    const pkg=JSON.parse(readFileSync(new URL('../../../modules/operations/server/package.json',import.meta.url),'utf8')) as {exports:Record<string,string>};
    expect(Object.keys(pkg.exports)).not.toContain('./adapters/work-task-alert-purchases');
    expect(Object.keys(pkg.exports)).not.toContain('./public/work-task-alert-purchases');
    expect(Object.values(pkg.exports).join('\n')).not.toContain('work-task-alert-purchases');
    const fixture=readFileSync(new URL('../../../tests/support/operations/staff-task-alert-fixture.ts',import.meta.url),'utf8');
    for(const wire of ['erpx-platform-composition','staff_task_alert_worker_fixture','ERPX_STAFF_TASK_ALERT_DATABASE_URL','ERPX_STAFF_TASK_ALERT_NOW','STAFF_TASK_ALERT_NATIVE_DATABASE_REQUIRED','STAFF_TASK_ALERT_WARNING_WINDOW_UNSUPPORTED','STAFF_TASK_ALERT_NATIVE_BUILD_FAILED']) expect(fixture).toContain(wire);
    for(const legacy of ['workTaskAlertReadScope','withWorkTaskAlert','@erpx/operations-server']) expect(fixture).not.toContain(legacy);
    const example=readFileSync(new URL('../../../tests/support/operations/rust-staff-task-alert-worker.rs',import.meta.url),'utf8');
    for(const wire of ['staff_task_alert_worker::run_once','ERPX_STAFF_TASK_ALERT_DATABASE_URL','ERPX_STAFF_TASK_ALERT_NOW','ExitCode::FAILURE']) expect(example).toContain(wire);
    const cargo=readFileSync(new URL('../../../platform/composition/Cargo.toml',import.meta.url),'utf8');
    expect(cargo).toContain('name = "staff_task_alert_worker_fixture"');
    expect(cargo).toContain('tests/support/operations/rust-staff-task-alert-worker.rs');
    expect(readFileSync(new URL('../../../platform/composition/src/lib.rs',import.meta.url),'utf8')).toContain('pub mod staff_task_alert_worker;');
    const integration=readFileSync(new URL('../../../tests/integration/operations/staff-task-alerts.test.ts',import.meta.url),'utf8');
    expect(integration).toContain('support/operations/staff-task-alert-fixture');
    expect(integration).not.toContain('work-task-alert-purchases');
    const root=new URL('../../../modules/operations/server/src/',import.meta.url);
    const walk=(dir:URL):string[]=>readdirSync(dir,{withFileTypes:true}).flatMap(entry=>{
      const path=new URL(entry.name,dir.href.endsWith('/')?dir.href:`${dir.href}/`);
      return entry.isDirectory()?walk(path):(entry.name.endsWith('.ts')||entry.name.endsWith('.tsx'))?[readFileSync(path,'utf8')]:[];
    });
    for(const source of walk(root)) {
      expect(source).not.toContain('work-task-alert-purchases');
      expect(source).not.toContain('workTaskAlertReadScope');
      expect(source).not.toContain('withWorkTaskAlert');
    }
  });
  it('keeps every native alert successor kind in the registry',()=>{
    const source=readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
    for(const kind of [
      'operations_rd_work_task_alert_source',
      'operations_rd_work_task_alert_image',
      'operations_rd_work_task_alert_recipient',
      'operations_rd_work_task_alert_recipient_project',
      'operations_rd_work_task_alert_recipient_frag2',
    ]) expect(source).toContain(kind);
    expect(source).toContain('assembled_fragment2_read');
  });
});

describe('native Operations work task image read plans',()=>{
  const adapter=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  const registry=()=>readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs',import.meta.url),'utf8');
  it('retires both composed TypeScript image literals',()=>{
    const completed=adapter('work-task-purchases.ts');
    expect(completed).not.toContain("const taskImageSql=`SELECT jsonb_build_object('task',to_jsonb(t)-'updated_at'");
    expect(completed).not.toContain("operationsApprovalImageSql('approvals'");
    expect(completed).not.toContain('operations_rd_work_task_image');
    expect(completed).not.toContain('withWorkTaskPurchasedCommand');
    expect(completed).not.toContain('completedImage=await taskImage(database,command.id,actor.companyId)');
  });
  it('registers both image reads in the native allow-list with the exact frozen literals',()=>{
    const source=registry();
    expect(source).toContain('operations_rd_work_task_image');
    expect(source).toContain('READ_WORK_TASK_IMAGE,');
    expect(source).toContain('operations_rd_work_task_alert_image');
    expect(source).toContain('READ_WORK_TASK_ALERT_IMAGE,');
    expect(source).toContain("'approvals',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(a)");
    expect(source).toContain("'approval',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(instance)");
  });
  it('retires the work-task purchase locks with withWorkTaskPurchasedCommand',()=>{
    expect(adapter('work-task-purchases.ts')).not.toContain('OPERATIONS_LOCK_WORK_TASK_PURCHASE_SOURCES');
    expect(adapter('work-task-purchases.ts')).not.toContain('nativeOperationsLock(');
  });
});

describe('native Operations caller-unit plans',()=>{
  const adapter=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  const contract=()=>JSON.parse(adapter('operations-caller-unit-plans.json')) as {lock:Record<string,string>;write:Record<string,string>};
  const registry=()=>adapter('native_operations_plan_sql.rs');
  const reads=()=>adapter('native_operations_read_sql.rs');
  it('pins ten fixed locks and the attachments version step byte-for-byte in Rust and TS',()=>{
    const plans=contract();
    expect(Object.keys(plans.lock)).toHaveLength(10);
    expect(Object.keys(plans.write)).toEqual(['operations_write_staff_task_version_step']);
    expect(plans.lock.operations_lock_project_task_source).toBe('LOCK TABLE staff_tasks IN SHARE ROW EXCLUSIVE MODE');
    expect(plans.lock.operations_lock_work_settlement_sources).toBe('LOCK TABLE staff_tasks,routine_templates,routine_schedules,routine_schedule_pauses,staff_task_delegations,operations_exceptions,operations_queue_policies,operations_exception_events IN SHARE MODE');
    expect(plans.write.operations_write_staff_task_version_step).toBe('UPDATE staff_tasks SET version=version+1,updated_at=? WHERE id=? AND version=?');
    const rust=registry();
    for(const [kind,sql] of [...Object.entries(plans.lock),...Object.entries(plans.write)]) {
      expect(rust).toContain(kind);
      // Rust binds this same JSON via include_str! (its contract test pins
      // length 10 + JSON FNV); every entry except the legacy routine lock
      // is additionally spelled literally in the Rust tests.
      if(kind!=='operations_lock_legacy_routine_sources')expect(rust).toContain(sql);
    }
  });
  it('prepares the selected lock or write on the caller unit with no local SQL',async()=>{
    const prepare=vi.fn(()=>({bind:vi.fn(()=>({run:async()=>({results:[],success:true,meta:{changes:0,duration:0}})})),all:vi.fn(),first:vi.fn()}));
    const db={prepare} as never;
    await nativeOperationsLock(OPERATIONS_LOCK_PROJECT_TASK_SOURCE,db).run();
    expect(prepare).toHaveBeenLastCalledWith('LOCK TABLE staff_tasks IN SHARE ROW EXCLUSIVE MODE');
    await nativeOperationsWrite(OPERATIONS_WRITE_STAFF_TASK_VERSION_STEP,db,[7,'task',3]).run();
    expect(prepare).toHaveBeenLastCalledWith('UPDATE staff_tasks SET version=version+1,updated_at=? WHERE id=? AND version=?');
  });
  it('retires every former inline lock and routes batches through the owner plan',()=>{
    for(const name of ['project-source-locks.ts','project-package-obligation-sources.ts','work-package-obligation-sources.ts','work-package-obligations.ts','people-evaluation-work-facts.ts','task-attachment-purchases.ts','task-attachment-read.ts']) {
      expect(adapter(name)).not.toContain('LOCK TABLE');
      expect(adapter(name)).toContain('nativeOperationsLock(');
    }
  });
  it('registers the fixed reads and synchronous guards in the native read allow-list',()=>{
    const source=reads();
    for(const kind of ['operations_rd_staff_people','operations_rd_roster_staff_people','operations_rd_project_structure_tasks','operations_rd_publish_handover_accessible','operations_rd_task_attachment_image','operations_rd_work_task_references_image','operations_rd_guard_staff_task_version','operations_rd_guard_policy_version','operations_rd_guard_policy_version_draft','operations_rd_guard_task_source_read','operations_rd_guard_task_version_states_draft','operations_rd_guard_task_version_states_revision','operations_rd_workforce_actor_scope_base','operations_rd_workforce_actor_scope_authority','operations_rd_workforce_actor_scope_hr','operations_rd_workforce_actor_scope_authority_hr','operations_rd_guard_workforce_actor_scope_base','operations_rd_guard_workforce_actor_scope_authority','operations_rd_guard_workforce_actor_scope_hr','operations_rd_guard_workforce_actor_scope_authority_hr','operations_rd_workforce_actor_scope_feature_base','operations_rd_workforce_actor_scope_feature_authority','operations_rd_workforce_actor_scope_feature_hr','operations_rd_workforce_actor_scope_feature_authority_hr']) {
      expect(source).toContain(kind);
    }
    expect(adapter('staff-policy.ts')).toContain('operations_rd_staff_people');
    expect(adapter('staff-policy.ts')).toContain('operations_rd_roster_staff_people');
    expect(adapter('handover.ts')).toContain('operations_rd_publish_handover_accessible');
    expect(adapter('task-attachment-read.ts')).toContain('operations_rd_task_attachment_image');
    expect(adapter('work-task-purchases.ts')).not.toContain('operations_rd_work_task_references_image');
    expect(adapter('identity-policy-version-guard.ts')).toContain('operations_rd_guard_policy_version');
    expect(adapter('attachments-service-facts.ts')).toContain('operations_rd_guard_staff_task_version');
  });
  it('plans the people-evaluation task image/rows census kinds in Rust with planner-invalid fallthrough',()=>{
    const source=reads();
    expect(source.split('operations_rd_people_evaluation_task_image_').length-1).toBe(166);
    expect(source.split('operations_rd_people_evaluation_task_rows_').length-1).toBe(166);
    const facts=adapter('people-evaluation-work-facts.ts');
    expect(facts).toContain('operations_rd_people_evaluation_task_image_true_true');
    expect(facts).toContain('operations_rd_people_evaluation_task_rows_wenf_penf_authhr_m1_both');
    expect(facts).toContain('operations_rd_people_evaluation_task_image_wnot_penf_finance');
    expect(facts).toContain('operations_rd_people_evaluation_task_rows_wenf_penf_authhr_unselected_handover_m1_finance');
    expect(facts).toContain('units.get(database)?.handover');
    expect(facts).toContain('operations_rd_people_evaluation_task_image_frag');
    expect(facts).toContain('operations_rd_people_evaluation_task_rows_frag');
    expect(facts).not.toContain('if(!records&&finance)');
    expect(facts).toContain('nativeOperationsReadFirst');
    expect(facts).toContain('nativeOperationsReadAll');
    expect(facts).not.toContain('operationsChildJsonSql');
    expect(facts).not.toContain('database.prepare');
    expect(facts).not.toContain('SELECT evaluation_task.id,evaluation_task.title');
    expect(facts).toContain("process.env.NODE_ENV==='production'");
  });
  it('plans the executive-main-evidence open-purchase census kinds and non-TRUE fragment kinds in Rust with planner-invalid fallthrough',()=>{
    const source=reads();
    expect(source.split('operations_rd_exec_main_evidence_search_').length-1).toBe(72);
    expect(source.split('operations_rd_exec_main_evidence_read_').length-1).toBe(18);
    expect(source.split('_evidence_search_dept_open_q0c0_frag"').length-1).toBe(1);
    expect(source.split('_evidence_read_branch_esc_frag"').length-1).toBe(1);
    expect(source.split('_evidence_search_dept_open_q0c0_frag_na"').length-1).toBe(1);
    expect(source.split('_evidence_read_branch_esc_frag_na"').length-1).toBe(1);
    const facts=adapter('executive-main-evidence-sources.ts');
    expect(facts).toContain('operations_rd_exec_main_evidence_search_dept_open_q0c0');
    expect(facts).toContain('operations_rd_exec_main_evidence_read_branch_esc');
    expect(facts).toContain('nativeOperationsReadAll');
    expect(facts).toContain('nativeOperationsReadFirst');
    expect(facts).toContain("purchase.where === 'TRUE'");
    expect(facts).toContain('company_feature_rollouts');
    expect(facts).not.toContain('evidenceSelect');
    expect(facts).not.toContain('db.prepare');
    expect(facts).toContain('operations_rd_exec_main_evidence_search_dept_open_q0c0_frag');
    expect(facts).toContain('operations_rd_exec_main_evidence_read_branch_esc_frag');
    expect(facts).toContain('nativeOperationsFragmentReadAll');
    expect(facts).toContain('nativeOperationsFragmentReadFirst');
    expect(facts).toContain('evidenceFragmentKind');
    expect(facts).toContain('SEARCH_FRAG_KINDS');
    expect(facts).toContain('READ_FRAG_KINDS');
    expect(facts).toContain('operations_rd_exec_main_evidence_search_dept_open_q0c0_frag_na');
    expect(facts).toContain('operations_rd_exec_main_evidence_read_branch_esc_frag_na');
    expect(facts).toContain('SEARCH_FRAG_NA_KINDS');
    expect(facts).toContain('READ_FRAG_NA_KINDS');
    expect(facts).toContain('evidenceFragmentUnavailable');
    expect(facts).not.toContain("nativeOperationsFragmentReadAll<OperationsEvidenceRow>('',");
    expect(facts).not.toContain("nativeOperationsFragmentReadFirst<OperationsEvidenceRow>('',");
  });
  it('dispatches executive-main-evidence non-TRUE purchases through fragment kinds and fails closed otherwise',async()=>{
    const purchaseMock=vi.mocked(workTaskProjectionReadScope) as any;
    const previous=process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    const previousNodeEnv=process.env.NODE_ENV;
    const previousCollab=process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
    process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company-1'}]});
    process.env.ERPX_NATIVE_COLLABORATION_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000});
    const fetchBodies:any[]=[];
    // plan() transports via nativeRequest (node:http, Host-preserving), not
    // fetch; the visibility chain's handover plan body is filtered out of
    // the evidence assertions below. The Collaboration inbox fragments in
    // the same chain still use fetch and are stubbed separately.
    const transport=await import('@erpx/platform-runtime-server/public/native-http');
    const fetchMock=vi.spyOn(transport,'nativeRequest').mockImplementation(async(_url:any,init:any)=>{
      const body=JSON.parse(String(init.body));
      fetchBodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:'SELECT 1',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    });
    const collabMock=vi.spyOn(globalThis,'fetch').mockImplementation(async()=>new Response(JSON.stringify({data:{sql:'SELECT 1',values:[]}}),{status:200,headers:{'content-type':'application/json'}}));
    const evidenceBodies=()=>fetchBodies.filter(b=>b.kind!=='operations_rd_project_social_handover_sources_readable');
    const actor={userId:'user-1',assignmentId:'assignment-1',role:'holding_owner',companyId:'company-1',branchId:'branch-1',departmentId:'dept-1',holdingId:'h1',holdingSlug:'acme',holdingName:'Acme',name:'T',email:'t@x',scope:{kind:'holding'},assignmentScope:'holding',inherited:false,modules:[],assignments:[],workspaces:[]} as never;
    const filters={from:'2026-01-01',to:'2026-01-31',currency:'USD'};
    const where='t.x=? AND t.y=?';
    const db=()=>{
      const prepared:{sql:string,values:unknown[]}[]=[];
      const stub:any={prepare(sql:string){const st:any={sql,values:[] as unknown[],bind(...v:unknown[]){st.values=v;prepared.push({sql,values:v});return st;},async all(){return{results:[]};},async first(){return null;}};return st;},batch:vi.fn(async()=>[{results:[],success:true,meta:{changes:0,duration:0}}]),prepared};
      return stub;
    };
    const run=async(metric:string,query:string,cursor:any,act:any,purchase:any,production=false)=>{
      purchaseMock.mockResolvedValue(purchase);
      vi.stubEnv('NODE_ENV',production?'production':(previousNodeEnv??'test'));
      fetchBodies.length=0;
      const stub=db();
      const ev=executiveMainEvidenceSources(stub);
      await ev.factsSearchOperationsEvidence(act,1700000000000,metric as never,{filters,query,limit:10,metric:metric as never},cursor);
      await ev.factsReadOperationsEvidence(act,1700000000000,metric as never,filters,'task-1');
      const bodies=evidenceBodies();
      return {kinds:bodies.map(b=>b.kind),values:bodies[0]?.values,runtimePredicate:bodies[0]?.runtimePredicate,prepared:stub.prepared as {sql:string,values:unknown[]}[]};
    };
    try{
      let out=await run('open-operations-exceptions','',null,actor,{where,args:[null,null]});
      expect(out.kinds).toEqual(['operations_rd_exec_main_evidence_search_dept_open_q0c0_frag','operations_rd_exec_main_evidence_read_dept_open_frag']);
      expect(out.runtimePredicate).toBe(where);
      expect(out.values).toHaveLength(26);
      out=await run('operations-escalations','abc',{sortAt:5,id:'t1'},{...(actor as any),departmentId:null},{where,args:[null,null]});
      expect(out.kinds).toEqual(['operations_rd_exec_main_evidence_search_branch_esc_q1c1_frag','operations_rd_exec_main_evidence_read_branch_esc_frag']);
      out=await run('exception-resolution-time','abc',null,actor,{where:'TRUE',args:[]});
      expect(out.kinds).toEqual(['operations_rd_exec_main_evidence_search_dept_rtime_q1c0','operations_rd_exec_main_evidence_read_dept_rtime']);
      expect(out.runtimePredicate).toBeUndefined();
      out=await run('open-operations-exceptions','',null,actor,{where,args:[null,null]},true);
      expect(out.kinds).toEqual(['operations_rd_exec_main_evidence_search_dept_open_q0c0_frag','operations_rd_exec_main_evidence_read_dept_open_frag']);
      expect(out.values).toHaveLength(26);
      out=await run('open-operations-exceptions','',null,{...(actor as any),assignmentId:''},{where,args:[null,null]});
      expect(out.kinds).toEqual(['operations_rd_exec_main_evidence_search_dept_open_q0c0_frag_na','operations_rd_exec_main_evidence_read_dept_open_frag_na']);
      expect(out.runtimePredicate).toBe(where);
      expect(out.values).toHaveLength(25);
      out=await run('open-operations-exceptions','',null,{...(actor as any),assignmentId:''},{where:'TRUE',args:[]});
      expect(out.kinds).toEqual(['operations_rd_exec_main_evidence_search_dept_open_q0c0_frag_na','operations_rd_exec_main_evidence_read_dept_open_frag_na']);
      expect(out.values).toHaveLength(23);
      out=await run('open-operations-exceptions','',null,{...(actor as any),assignmentId:''},{where,args:[null,null]},true);
      expect(out.kinds).toEqual(['operations_rd_exec_main_evidence_search_dept_open_q0c0_frag_na','operations_rd_exec_main_evidence_read_dept_open_frag_na']);
      expect(out.values).toHaveLength(25);
      await expect(run('open-operations-exceptions','',null,actor,{where:'t.x=?; DROP TABLE t',args:[null]})).rejects.toMatchObject({status:503});
      out=await run('open-operations-exceptions','',null,actor,{where:'EXISTS(company_feature_rollouts)',args:[]});
      expect(out.kinds).toEqual(['operations_rd_exec_main_evidence_search_dept_open_q0c0_frag','operations_rd_exec_main_evidence_read_dept_open_frag']);
      // Gate-rejected classes (engineering marker without prod+eng
      // context, placeholder/bind mismatch) fail closed locally with the
      // bridge-identical 503 and never reach the planner (no '' kind fetch).
      await expect(run('open-operations-exceptions','',null,actor,{where:'EXISTS(engineering_subject)',args:[]})).rejects.toMatchObject({status:503,code:'OPERATIONS_NATIVE_READ_UNAVAILABLE'});
      expect(evidenceBodies()).toHaveLength(0);
      await expect(run('open-operations-exceptions','',null,actor,{where:'EXISTS(engineering_subject)',args:[]},true)).rejects.toMatchObject({status:503,code:'OPERATIONS_NATIVE_READ_UNAVAILABLE'});
      expect(evidenceBodies()).toHaveLength(0);
      await expect(run('open-operations-exceptions','',null,actor,{where:'t.x=?',args:[null,null]})).rejects.toMatchObject({status:503,code:'OPERATIONS_NATIVE_READ_UNAVAILABLE'});
      expect(evidenceBodies()).toHaveLength(0);
      await expect(run('open-operations-exceptions','',null,actor,{where:'',args:[]})).rejects.toMatchObject({status:503,code:'OPERATIONS_NATIVE_READ_UNAVAILABLE'});
      expect(evidenceBodies()).toHaveLength(0);
    }finally{
      fetchMock.mockRestore();
      collabMock.mockRestore();
      vi.unstubAllEnvs();
      purchaseMock.mockResolvedValue({where:'TRUE',args:[]});
      if(previous===undefined)delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=previous;
      if(previousCollab===undefined)delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;else process.env.ERPX_NATIVE_COLLABORATION_CONFIG=previousCollab;
    }
  });
  it('dispatches every executive-main-evidence vis/metric/query/cursor shape through fragment kinds for non-TRUE purchases',async()=>{
    const purchaseMock=vi.mocked(workTaskProjectionReadScope) as any;
    const previous=process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    const previousCollab=process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
    process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company-1'}]});
    process.env.ERPX_NATIVE_COLLABORATION_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000});
    const fetchBodies:any[]=[];
    const transport=await import('@erpx/platform-runtime-server/public/native-http');
    const fetchMock=vi.spyOn(transport,'nativeRequest').mockImplementation(async(_url:any,init:any)=>{
      const body=JSON.parse(String(init.body));
      fetchBodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:'SELECT 1',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    });
    const collabMock=vi.spyOn(globalThis,'fetch').mockImplementation(async()=>new Response(JSON.stringify({data:{sql:'SELECT 1',values:[]}}),{status:200,headers:{'content-type':'application/json'}}));
    const evidenceBodies=()=>fetchBodies.filter(b=>b.kind!=='operations_rd_project_social_handover_sources_readable');
    const baseActor={userId:'user-1',assignmentId:'assignment-1',role:'holding_owner',companyId:'company-1',branchId:'branch-1',departmentId:'dept-1',holdingId:'h1',holdingSlug:'acme',holdingName:'Acme',name:'T',email:'t@x',scope:{kind:'holding'},assignmentScope:'holding',inherited:false,modules:[],assignments:[],workspaces:[]} as never;
    const filters={from:'2026-01-01',to:'2026-01-31',currency:'USD'};
    const stub:any={prepare(sql:string){const st:any={sql,values:[] as unknown[],bind(...v:unknown[]){st.values=v;return st;},async all(){return{results:[]};},async first(){return null;}};return st;},batch:vi.fn(async()=>[{results:[],success:true,meta:{changes:0,duration:0}}])};
    // Representative non-TRUE purchase fragments for the shadow/enforced
    // web classes: kind selection is fragment-invariant (the fragment
    // splices verbatim at the Rust marker), so each shape must land on
    // the same _frag/_frag_na kind with the predicate passed through.
    const purchases=[
      {where:'(w.x=? AND w.y=?)',args:['a','b']},
      {where:'(e.x=? AND e.y=? AND e.z=? AND e.w=?)',args:[1,2,3,4]},
      {where:'EXISTS(company_feature_rollouts)',args:[] as unknown[]},
    ];
    const metrics=[['open-operations-exceptions','OPEN',24],['exception-resolution-time','RTIME',25],['operations-escalations','ESC',26]] as const;
    const ev=executiveMainEvidenceSources(stub);
    try{
      for(const purchase of purchases){
        purchaseMock.mockResolvedValue(purchase);
        for(const assigned of [true,false]){
          for(const dept of [true,false]){
            const act:any={...(baseActor as any),assignmentId:assigned?'assignment-1':'',departmentId:dept?'dept-1':null};
            const vis=dept?'dept':'branch';
            for(const [metric,short,readBase] of metrics){
              const na=assigned?0:-1;
              fetchBodies.length=0;
              await ev.factsReadOperationsEvidence(act,1700000000000,metric as never,filters,'task-1');
              expect(evidenceBodies().map(b=>b.kind)).toEqual([`operations_rd_exec_main_evidence_read_${vis}_${short.toLowerCase()}${assigned?'_frag':'_frag_na'}`]);
              expect(evidenceBodies()[0].runtimePredicate).toBe(purchase.where);
              expect(evidenceBodies()[0].values).toHaveLength(readBase+na+purchase.args.length);
              for(const query of ['', 'abc']){
                for(const cursor of [null,{sortAt:5,id:'t1'}]){
                  fetchBodies.length=0;
                  await ev.factsSearchOperationsEvidence(act,1700000000000,metric as never,{filters,query,limit:10,metric:metric as never},cursor);
                  const q=query?1:0,c=cursor?1:0;
                  expect(evidenceBodies().map(b=>b.kind)).toEqual([`operations_rd_exec_main_evidence_search_${vis}_${short.toLowerCase()}_q${q}c${c}${assigned?'_frag':'_frag_na'}`]);
                  expect(evidenceBodies()[0].runtimePredicate).toBe(purchase.where);
                  expect(evidenceBodies()[0].values).toHaveLength(readBase+na+q+(c?2:0)+purchase.args.length);
                }
              }
            }
          }
        }
      }
      // TRUE purchase: flat kind with assignment, frag_na without.
      purchaseMock.mockResolvedValue({where:'TRUE',args:[]});
      fetchBodies.length=0;
      await ev.factsSearchOperationsEvidence(baseActor,1700000000000,'open-operations-exceptions',{filters,query:'',limit:10,metric:'open-operations-exceptions'},null);
      expect(evidenceBodies().map(b=>b.kind)).toEqual(['operations_rd_exec_main_evidence_search_dept_open_q0c0']);
      expect(evidenceBodies()[0].runtimePredicate).toBeUndefined();
      fetchBodies.length=0;
      await ev.factsSearchOperationsEvidence({...(baseActor as any),assignmentId:''} as never,1700000000000,'open-operations-exceptions',{filters,query:'',limit:10,metric:'open-operations-exceptions'},null);
      expect(evidenceBodies().map(b=>b.kind)).toEqual(['operations_rd_exec_main_evidence_search_dept_open_q0c0_frag_na']);
      expect(evidenceBodies()[0].runtimePredicate).toBe('TRUE');
    }finally{
      fetchMock.mockRestore();
      collabMock.mockRestore();
      purchaseMock.mockResolvedValue({where:'TRUE',args:[]});
      if(previous===undefined)delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=previous;
      if(previousCollab===undefined)delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;else process.env.ERPX_NATIVE_COLLABORATION_CONFIG=previousCollab;
    }
  });
  it('passes people-evaluation fragments verbatim and fails gate-rejected fragments closed locally',async()=>{
    const ordinaryMock=vi.mocked(evaluationOrdinaryTaskReadScope) as any;
    const projectMock=vi.mocked(peopleEvaluationProjectTaskReadScope) as any;
    const previous=process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company-1'}]});
    const fetchBodies:any[]=[];
    const transport=await import('@erpx/platform-runtime-server/public/native-http');
    const fetchMock=vi.spyOn(transport,'nativeRequest').mockImplementation(async(_url:any,init:any)=>{
      const body=JSON.parse(String(init.body));
      fetchBodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:'SELECT 1',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    });
    const stub:any={prepare(sql:string){const st:any={sql,values:[] as unknown[],bind(...v:unknown[]){st.values=v;return st;},async all(){return{results:[]};},async first(){return null;}};return st;},batch:vi.fn(async()=>[{results:[],success:true,meta:{changes:0,duration:0}}])};
    const act:any={userId:'user-1',assignmentId:'assignment-1',role:'holding_owner',companyId:'company-1',branchId:'branch-1',departmentId:'dept-1',holdingId:'h1',holdingSlug:'acme'};
    const scopeWith=(where:string,args:unknown[])=>{ordinaryMock.mockResolvedValue({where,args});projectMock.mockResolvedValue({where:'TRUE',args:[]});};
    const expectedWhere=(where:string)=>`CASE WHEN evaluation_task.project_id IS NULL THEN (${where}) ELSE (TRUE) END`;
    try{
      vi.stubEnv('NODE_ENV','test');
      scopeWith('(x=?)',['a']);
      fetchBodies.length=0;
      await peopleEvaluationTaskSourceImage(stub,act);
      expect(fetchBodies.map(b=>b.kind)).toEqual(['operations_rd_people_evaluation_task_image_frag']);
      expect(fetchBodies[0].runtimePredicate).toBe(expectedWhere('(x=?)'));
      expect(fetchBodies[0].values).toEqual(['a','company-1']);
      fetchBodies.length=0;
      await peopleEvaluationStaffWorkFacts(stub).readEvaluationEvidenceSourcesTasksprojectslearning('company-1','user-1',null,null,null,null,null,null,act);
      expect(fetchBodies.map(b=>b.kind)).toEqual(['operations_rd_people_evaluation_task_rows_frag']);
      expect(fetchBodies[0].runtimePredicate).toBe(expectedWhere('(x=?)'));
      expect(fetchBodies[0].values).toHaveLength(9);
      for(const [where,args] of [['(engineering_subject.x=?)',['a']],['(x=? AND y=?)',['a']],['x;y',[]]] as const){
        scopeWith(where,[...args]);
        fetchBodies.length=0;
        await expect(peopleEvaluationTaskSourceImage(stub,act)).rejects.toMatchObject({status:503,code:'OPERATIONS_NATIVE_READ_UNAVAILABLE'});
        expect(fetchBodies).toHaveLength(0);
        await expect(peopleEvaluationStaffWorkFacts(stub).readEvaluationEvidenceSourcesTasksprojectslearning('company-1','user-1',null,null,null,null,null,null,act)).rejects.toMatchObject({status:503,code:'OPERATIONS_NATIVE_READ_UNAVAILABLE'});
        expect(fetchBodies).toHaveLength(0);
      }
    }finally{
      fetchMock.mockRestore();
      vi.unstubAllEnvs();
      ordinaryMock.mockResolvedValue({where:'TRUE',args:[]});
      projectMock.mockResolvedValue({where:'TRUE',args:[]});
      if(previous===undefined)delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=previous;
    }
  });
  it('plans the executive-metric enforced my-tasks/routines subset kinds in Rust',()=>{
    const source=reads();
    expect(source.split('operations_rd_exec_metric_my_tasks_').length-1).toBe(19);
    expect(source.split('operations_rd_exec_metric_routines_').length-1).toBe(24);
    const facts=adapter('executive-metric-projections.ts');
    expect(facts).toContain('operations_rd_exec_metric_my_tasks_wnot_p0_m0_auth');
    expect(facts).toContain('operations_rd_exec_metric_routines_wenf_penf_auth_hr');
    expect(facts).toContain('myTasksEnforcedKind');
    expect(facts).toContain('routinesEnforcedKind');
    expect(facts).toContain("process.env.NODE_ENV === 'production'");
    expect(facts).toContain('company_feature_rollouts');
    expect(facts).not.toContain('countProjectionSql');
    expect(facts).not.toContain('.prepare(');
    expect(facts).toContain('operations_rd_exec_metric_my_tasks_frag');
    expect(facts).not.toContain('OPERATIONS_RD_EXEC_METRIC_ROUTINES_FRAG');
    expect(source.split('_frag').length-1).toBeGreaterThanOrEqual(20);
    expect(facts).toContain('operations_rd_exec_metric_exception_resolution_time_month_bscope_frag');
    expect(facts).toContain('operations_rd_exec_metric_operations_escalations_default_dscope_frag');
    expect(facts).toContain('nativeOperationsFragmentReadSql');
    expect(facts).toContain('purchaseFragmentKind');
    expect(facts).toContain('EXEC_METRIC_EXCEPTION_FRAGMENT_KINDS');
    expect(source.split('_frag_na').length-1).toBe(54);
    expect(facts).toContain('operations_rd_exec_metric_exception_resolution_time_month_bscope_frag_na');
    expect(facts).toContain('EXEC_METRIC_ESCALATIONS_FRAGMENT_NA_KINDS');
    // Census: every bridge exec-metric kind is registered in Rust, and
    // every Rust exec-metric kind is referenced from TS as string-literal
    // kinds; no TS-composed fallback SQL remains.
    const bridge=adapter('native-operations-read.ts');
    const bridgeKinds=[...bridge.matchAll(/OPERATIONS_RD_EXEC_METRIC[A-Z0-9_]* = '(operations_rd_exec_metric[A-Za-z0-9_]+)'/g)].map(m=>m[1]);
    const rustKinds=[...source.matchAll(/pub const RD_EXEC_METRIC[A-Z0-9_]*: &str = "(operations_rd_exec_metric[A-Za-z0-9_]+)"/g)].map(m=>m[1]);
    expect(bridgeKinds).toHaveLength(0);
    expect(rustKinds).toHaveLength(141);
    for(const k of bridgeKinds)expect(rustKinds).toContain(k);
    const literalKinds=new Set([...facts.matchAll(/'(operations_rd_exec_metric[A-Za-z0-9_]+)'/g)].map(m=>m[1]));
    for(const k of rustKinds)expect(bridgeKinds.includes(k)||literalKinds.has(k)).toBe(true);
    expect(facts).not.toContain('let sql');
    expect(facts).toContain("nativeOperationsReadSql('', values)");
    const recordPurchases=adapter('record-purchases.ts');
    expect(source.split('operations_rd_record_work_probe_notask_').length-1).toBe(4);
    expect(source.split('operations_rd_record_work_probe_task_').length-1).toBe(64);
    expect(source.split('operations_rd_record_work_probe_task_base_unselected_handover_').length-1).toBe(4);
    expect(source).toContain('operations_rd_record_work_probe_task_auth_hr_unselected_handover_p1m1');
    expect(source.split('operations_rd_record_work_probe_task_base_unselected_').length-1).toBe(8);
    expect(source).toContain('operations_rd_record_work_probe_task_auth_hr_unselected_p1m1');
    expect(source.split('operations_rd_record_work_probe_task_base_handover_').length-1).toBe(4);
    expect(source).toContain('operations_rd_record_work_probe_task_auth_handover_p1m1');
    expect(recordPurchases).toContain('units.get(database)?.handover');
    expect(source.split('operations_rd_metric_task_project_probe_').length-1).toBe(105);
    expect(source.split('operations_rd_metric_task_project_probe_wenf_p0_m0_base_unselected_handover').length-1).toBe(1);
    expect(recordPurchases).toContain('operations_rd_metric_task_project_probe_wenf_p1_m1_auth_hr_unselected_handover');
    expect(source.split('operations_rd_record_work_probe_frag').length-1).toBe(1);
    expect(source.split('operations_rd_metric_task_project_probe_frag').length-1).toBe(1);
    expect(source.split('operations_rd_metric_routine_project_probe_frag').length-1).toBe(1);
    expect(source.split('operations_rd_people_evaluation_task_image_frag').length-1).toBe(1);
    expect(source.split('operations_rd_people_evaluation_task_rows_frag').length-1).toBe(1);
    expect(recordPurchases).toContain('probeFragmentKind');
    expect(recordPurchases).toContain('probeFragmentUnavailable');
    expect(recordPurchases).not.toContain("nativeOperationsFragmentReadFirst('',");
    expect(recordPurchases).not.toContain("nativeOperationsFragmentReadFirst<{allowed:unknown}>('',");
    expect(adapter('people-evaluation-work-facts.ts')).toContain('evalFragmentKind');
    expect(adapter('people-evaluation-work-facts.ts')).toContain('evalFragmentUnavailable');
    expect(adapter('people-evaluation-work-facts.ts')).not.toContain("nativeOperationsFragmentReadFirst<{image:string}>('',");
    expect(adapter('people-evaluation-work-facts.ts')).not.toContain("nativeOperationsFragmentReadAll<Row>('',");
    expect(source.split('operations_rd_metric_task_project_probe_wnot_p0_m0_base_unselected').length-1).toBe(1);
    expect(recordPurchases).toContain('operations_rd_metric_task_project_probe_wshadow_p0_m1_auth_hr_unselected');
    expect(source.split('operations_rd_metric_task_project_probe_wenf_p0_m0_base_unselected').length-1).toBe(2);
    expect(recordPurchases).toContain('operations_rd_metric_task_project_probe_wenf_p1_m1_auth_hr_unselected');
    expect(source.split('operations_rd_metric_task_project_probe_wenf_p0_m0_base_handover').length-1).toBe(1);
    expect(recordPurchases).toContain('operations_rd_metric_task_project_probe_wenf_p1_m1_auth_hr_handover');
    expect(source.split('operations_rd_work_task_social_source_probe_frag').length-1).toBe(1);
    expect(source.split('operations_rd_staff_task_read_row_frag').length-1).toBe(1);
    expect(source.split('operations_rd_staff_task_read_list_frag').length-1).toBe(1);
    expect(adapter('work-task-purchases.ts')).toContain('nativeOperationsFragmentReadSql');
    expect(adapter('work-task-purchases.ts')).not.toContain("nativeOperationsFragmentReadSql('',");
    expect(adapter('work-task-purchases.ts')).toContain("new ApiError(503,'OPERATIONS_NATIVE_READ_UNAVAILABLE'");
    expect(adapter('staff-task-read.ts')).toContain('operations_rd_staff_task_read_row_frag');
    expect(adapter('staff-tasks.ts')).toContain('operations_rd_staff_task_read_list_frag');
    expect(adapter('staff-tasks.ts')).toContain('nativeOperationsFragmentReadAll');
    expect(adapter('staff-tasks.ts')).not.toContain('taskSelect()');
    expect(adapter('staff-tasks.ts')).not.toContain('LIMIT 250`');
    expect(recordPurchases).not.toContain('operations_rd_record_work_probe_notask_base');
    expect(source).toContain('operations_rd_record_work_probe_task_hr_p1m1');
    expect(recordPurchases).toContain('operations_rd_metric_task_project_probe_wenf_p1_m1_base');
    expect(recordPurchases).not.toContain('projectSourceProbe');
  });
});

describe('closed Operations task and workforce scope variants',()=>{
  const adapter=(name:string)=>readFileSync(new URL(`../../../modules/operations/server/src/adapters/${name}`,import.meta.url),'utf8');
  it('routes the two closed task guard families through native kinds',()=>{
    const states=adapter('staff-tasks.ts'),source=adapter('staff-task-read.ts');
    expect(states).toContain('operations_rd_guard_task_version_states_draft');
    expect(states).toContain('operations_rd_guard_task_version_states_revision');
    expect(states).toContain('TASK_REVISION_STATES');
    expect(states).not.toContain("states.map(() => \"?\")");
    expect(source).toContain('operations_rd_guard_task_source_read');
    expect(source).not.toContain('assertion(database,key,step,`EXISTS(${taskSelect()}');
  });
  it('selects the closed workforce scope witness by the enumerated actor shape',async()=>{
    const previous=process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company'}]});
    const transport=await import('@erpx/platform-runtime-server/public/native-http');
    const fetchMock=vi.spyOn(transport,'nativeRequest').mockImplementation(async()=>new Response(JSON.stringify({data:{statements:[{sql:'SELECT 1',values:[]}]}}),{status:200,headers:{'content-type':'application/json'}}));
    try{
      const base={companyId:'company',userId:'user',assignmentId:'assignment',role:'owner',branchId:'branch',departmentId:null,holdingId:'holding',holdingSlug:'acme',email:'u@example.com',iam:{queuedAssignmentVersion:3,roleRevision:4,identityVersion:5,emergencyUntil:null}} as never;
      const db={batch:vi.fn(async()=>[{results:[],success:true,meta:{changes:0,duration:0}}]),prepare:vi.fn(()=>({bind:()=>({})}))} as never;
      await nativeWorkforceActorScopeExists(db,base);
      const body=JSON.parse(String(fetchMock.mock.calls[0]![1]!.body));
      expect(body.kind).toBe('operations_rd_workforce_actor_scope_base');
      expect(body.values).toHaveLength(19);
      await nativeWorkforceActorScopeFeatureExists(db,base);
      const feature=JSON.parse(String(fetchMock.mock.calls[1]![1]!.body));
      expect(feature.kind).toBe('operations_rd_workforce_actor_scope_feature_base');
      expect(feature.values).toHaveLength(19);
    }finally{
      fetchMock.mockRestore();
      if(previous===undefined)delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=previous;
    }
  });
});

describe('executive-metric enforced subset dispatch',()=>{
  const purchaseMock=vi.mocked(workTaskProjectionReadScope) as any;
  const ENV_KEYS=['ERPX_APPS_PACKAGE_ENFORCEMENT','ERPX_PROJECTS_PACKAGE_ENFORCEMENT','ERPX_PMS_PACKAGE_ENFORCEMENT','ERPX_ENVIRONMENT','ERPX_DATABASE_MANIFEST','BETTER_AUTH_SECRET','ERPX_NATIVE_OPERATIONS_READ_CONFIG'] as const;
  function loadLocalRuntimeEnv(){
    try{
      const text=readFileSync(new URL('../../../.env.local',import.meta.url),'utf8');
      for(const line of text.split('\n')){
        const match=/^(ERPX_DATABASE_MANIFEST|BETTER_AUTH_SECRET)=(.*)$/.exec(line.trim());
        if(match&&!process.env[match[1]])process.env[match[1]]=match[2].replace(/^["']|["']$/g,'');
      }
    }catch{/* enforced cases assert below when unavailable */}
  }
  it('selects only the proved enforced my-tasks/routines kinds and fragments otherwise',async()=>{
    loadLocalRuntimeEnv();
    const saved=Object.fromEntries(ENV_KEYS.map(k=>[k,process.env[k]]));
    const previousCollab=process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
    process.env.ERPX_NATIVE_COLLABORATION_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000});
    const fetchBodies:any[]=[];
    const transport=await import('@erpx/platform-runtime-server/public/native-http');
    const fetchMock=vi.spyOn(transport,'nativeRequest').mockImplementation(async(_url:any,init:any)=>{
      const body=JSON.parse(String(init.body));
      fetchBodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:'SELECT 1',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    });
    const collabMock=vi.spyOn(globalThis,'fetch').mockImplementation(async()=>new Response(JSON.stringify({data:{sql:'SELECT 1',values:[]}}),{status:200,headers:{'content-type':'application/json'}}));
    const metricBodies=()=>fetchBodies.filter(b=>b.kind!=='operations_rd_project_social_handover_sources_readable');
    const actor={userId:'user-1',assignmentId:'assignment-1',role:'holding_owner',companyId:'company-1',branchId:'branch-1',departmentId:'dept-1',holdingId:'h1',holdingSlug:'acme',holdingName:'Acme',name:'T',email:'t@x',scope:{kind:'holding'},assignmentScope:'holding',inherited:false,modules:[],assignments:[],workspaces:[]} as never;
    const filters={from:'2026-01-01',to:'2026-12-31',currency:'THB'};
    const modes=(w:string,p:string,m:string)=>{process.env.ERPX_APPS_PACKAGE_ENFORCEMENT=w;process.env.ERPX_PROJECTS_PACKAGE_ENFORCEMENT=p;process.env.ERPX_PMS_PACKAGE_ENFORCEMENT=m;process.env.ERPX_ENVIRONMENT='local';};
    const db=()=>{
      const prepared:{sql:string,values:unknown[]}[]=[];
      const stub:any={prepare(sql:string){const st:any={sql,values:[] as unknown[],bind(...v:unknown[]){st.values=v;prepared.push({sql,values:v});return st;},async all(){return{results:[]};},async first(){return null;}};return st;},batch:vi.fn(async()=>[{results:[],success:true,meta:{changes:0,duration:0}}]),prepared};
      return stub;
    };
    const run=async(metric:string,w:string,p:string,m:string,nargs:number,act:any=actor,production=false,breakdown='default',purchaseWhere?:string,routineWhere?:string)=>{
      modes(w,p,m);
      vi.stubEnv('NODE_ENV',production?'production':(saved.NODE_ENV??'test'));
      purchaseMock.mockResolvedValue({where:purchaseWhere??'?'.repeat(nargs),args:Array(nargs).fill(null)});
      const shapedAct=metric==='routines'?{...act,...(nargs>=31?{authority:{sessionId:'session-1',revision:1,assignmentVersion:1},iam:{hrAppointmentVersion:1}}:nargs>=27?{authority:{sessionId:'session-1',revision:1,assignmentVersion:1},iam:{}}:nargs>=25?{authority:undefined,iam:{hrAppointmentVersion:1}}:{authority:undefined,iam:{}})}:act;
      fetchBodies.length=0;
      const stub=db();
      await readExecutiveMetricProjection(stub,shapedAct,metric as never,filters,breakdown as never);
      const bodies=metricBodies();
      return {kinds:bodies.map(b=>b.kind),values:bodies[0]?.values,runtimePredicate:bodies[0]?.runtimePredicate,prepared:stub.prepared as {sql:string,values:unknown[]}[]};
    };
    try{
      process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3999',timeoutMs:1000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h1',companyId:'company-1'}]});
      let out=await run('my-tasks','enforced','disabled','disabled',107);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_my_tasks_wenf_p0_m0_auth']);
      expect(out.values).toHaveLength(115);
      out=await run('my-tasks','shadow','shadow','shadow',28);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_my_tasks_wnot_p0_m0_auth_hr']);
      expect(out.values).toHaveLength(36);
      out=await run('my-tasks','disabled','shadow','enforced',53);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_my_tasks_wdis_pshadow_m1_auth']);
      expect(out.values).toHaveLength(61);
      out=await run('my-tasks','enforced','disabled','disabled',107,{...(actor as any),assignmentId:''});
      expect(out.kinds).toEqual(['operations_rd_exec_metric_my_tasks_frag']);
      out=await run('my-tasks','enforced','disabled','disabled',107,actor,true);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_my_tasks_frag']);
      out=await run('my-tasks','shadow','shadow','shadow',18);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_my_tasks_frag']);
      out=await run('routines','enforced','disabled','disabled',27);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_routines_wenf_auth']);
      expect(out.values).toHaveLength(33);
      out=await run('routines','disabled','enforced','disabled',32);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_routines_penf_auth_hr']);
      expect(out.values).toHaveLength(38);
      out=await run('routines','enforced','enforced','disabled',28);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_routines_wenf_penf_auth']);
      expect(out.values).toHaveLength(34);
      out=await run('routines','enforced','disabled','disabled',21);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_routines_wenf_base']);
      out=await run('routines','enforced','disabled','disabled',21,actor,false,'default',undefined,'?'.repeat(21));
      expect(out.kinds).toEqual(['operations_rd_exec_metric_routines_wenf_base']);
      expect(out.values).toHaveLength(27);
      out=await run('routines','enforced','disabled','disabled',21,{...(actor as any),assignmentId:''});
      expect(out.kinds).toEqual(['operations_rd_exec_metric_routines_wenf_base']);
      out=await run('routines','enforced','disabled','disabled',21,actor,true,'default',undefined,`EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.module_id='operations' AND (f.rollout_state='available' AND FALSE))`);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_routines_wenf_base_prod_unbuilt']);
      out=await run('exception-resolution-time','enforced','disabled','disabled',107);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_exception_resolution_time_default_dscope_frag']);
      expect(out.values).toHaveLength(131);
      expect(out.runtimePredicate).toBe('?'.repeat(107));
      out=await run('exception-resolution-time','enforced','disabled','disabled',107,actor,false,'month');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_exception_resolution_time_month_dscope_frag']);
      out=await run('exception-resolution-time','disabled','disabled','disabled',0,actor,false,'month','TRUE');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_exception_resolution_time_month_dscope']);
      expect(out.values).toHaveLength(24);
      out=await run('exception-resolution-time','disabled','disabled','disabled',0,{...(actor as any),assignmentId:''},false,'month','TRUE');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_exception_resolution_time_month_dscope_na']);
      expect(out.values).toHaveLength(23);
      out=await run('exception-resolution-time','disabled','disabled','disabled',0,{...(actor as any),assignmentId:'',departmentId:null},false,'default','TRUE');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_exception_resolution_time_default_bscope_na']);
      expect(out.values).toHaveLength(23);
      out=await run('open-operations-exceptions','enforced','enforced','enforced',123,{...(actor as any),departmentId:null},false,'status');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_status_bscope_frag']);
      expect(out.values).toHaveLength(146);
      out=await run('operations-escalations','enforced','disabled','disabled',107,actor,false,'department');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_operations_escalations_department_dscope_frag']);
      expect(out.values).toHaveLength(131);
      out=await run('open-operations-exceptions','enforced','disabled','disabled',107,actor,false,'age-band');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_age_band_dscope_frag']);
      expect(out.values).toHaveLength(133);
      expect(typeof out.values[0]).toBe('number');
      expect(out.values[0]).toBe(out.values[1]);
      expect(out.values[1]).toBe(out.values[2]);
      expect(out.values[3]).toBe('company-1');
      out=await run('open-operations-exceptions','enforced','disabled','disabled',107,actor,true,'age-band');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_age_band_dscope_frag']);
      expect(out.values).toHaveLength(133);
      expect(typeof out.values[0]).toBe('number');
      expect(out.values[0]).toBe(out.values[1]);
      expect(out.values[1]).toBe(out.values[2]);
      expect(out.values[3]).toBe('company-1');
      out=await run('operations-escalations','disabled','disabled','disabled',0,actor,false,'age-band','TRUE');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_operations_escalations_age_band_dscope']);
      expect(out.values).toHaveLength(27);
      expect(out.values[0]).toBe(out.values[1]);
      expect(out.values[1]).toBe(out.values[2]);
      expect(out.values[3]).toBe('company-1');
      out=await run('open-operations-exceptions','enforced','disabled','disabled',57,{...(actor as any),assignmentId:''},false,'age-band');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_age_band_dscope_frag_na']);
      expect(out.values).toHaveLength(82);
      out=await run('open-operations-exceptions','disabled','disabled','disabled',0,{...(actor as any),assignmentId:''},false,'status','TRUE');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_status_dscope_na']);
      expect(out.values).toHaveLength(22);
      out=await run('operations-escalations','disabled','disabled','disabled',0,{...(actor as any),assignmentId:'',departmentId:null},false,'age-band','TRUE');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_operations_escalations_age_band_bscope_na']);
      expect(out.values).toHaveLength(26);
      expect(typeof out.values[0]).toBe('number');
      expect(out.values[0]).toBe(out.values[1]);
      expect(out.values[1]).toBe(out.values[2]);
      expect(out.values[3]).toBe('company-1');
      out=await run('open-operations-exceptions','disabled','disabled','disabled',0,actor,false,'status','TRUE');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_status_dscope']);
      expect(out.values).toHaveLength(23);
      out=await run('open-operations-exceptions','enforced','disabled','disabled',107,actor,true,'status');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_status_dscope_frag']);
      out=await run('open-operations-exceptions','enforced','disabled','disabled',41,actor,false,'status');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_status_dscope_frag']);
      expect(out.values).toHaveLength(64);
      out=await run('open-operations-exceptions','enforced','disabled','disabled',49,actor,false,'status');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_status_dscope_frag']);
      expect(out.values).toHaveLength(72);
      out=await run('open-operations-exceptions','enforced','disabled','disabled',57,{...(actor as any),assignmentId:''},false,'status');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_open_operations_exceptions_status_dscope_frag_na']);
      expect(out.values).toHaveLength(79);
      out=await run('exception-resolution-time','enforced','disabled','disabled',107,{...(actor as any),role:undefined},false,'month');
      expect(out.kinds).toEqual(['operations_rd_exec_metric_exception_resolution_time_month_dscope_frag']);
      expect(out.values).toHaveLength(131);
      out=await run('exception-resolution-time','enforced','enforced','enforced',109);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_exception_resolution_time_default_dscope_frag']);
      expect(out.values).toHaveLength(133);
      out=await run('open-operations-exceptions','enforced','disabled','disabled',107,actor,false,'status','EXISTS(x)');
      expect(out.kinds).toEqual(['']);
      out=await run('open-operations-exceptions','enforced','disabled','disabled',107,actor,false,'status','TRUE; DROP');
      expect(out.kinds).toEqual(['']);
      out=await run('exception-resolution-time','shadow','shadow','shadow',18);
      expect(out.kinds).toEqual(['operations_rd_exec_metric_exception_resolution_time_default_dscope_frag']);
      expect(out.values).toHaveLength(42);
    }finally{
      fetchMock.mockRestore();
      collabMock.mockRestore();
      vi.unstubAllEnvs();
      for(const k of ENV_KEYS){if(saved[k]===undefined)delete process.env[k];else process.env[k]=saved[k];}
      if(previousCollab===undefined)delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;else process.env.ERPX_NATIVE_COLLABORATION_CONFIG=previousCollab;
      purchaseMock.mockResolvedValue({where:'TRUE',args:[]});
    }
  });
});
