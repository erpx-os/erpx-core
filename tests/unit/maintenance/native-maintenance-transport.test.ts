import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {
  createNativeMaintenanceClient,
  nativeMaintenanceConfiguration,
  NativeMaintenanceError,
  type NativeMaintenancePageContext,
} from '../../../modules/assets/ui/src/adapters/server/native-maintenance';
vi.mock('server-only',()=>({}));
vi.mock('next/headers',()=>({headers:async()=>new Headers({host:'acme.example.com',cookie:'__Host-erpx-product=session'})}));
vi.mock('@erpx/platform-runtime-server/public/native-http',()=>({nativeRequest:(url:URL,init:{method?:string;headers:Record<string,string>})=>fetch(url,init)}));
vi.mock('@erpx/identity-access-server/public/iam-permissions',()=>({requirePermission:()=>{}}));
vi.mock('../../../platform/runtime/server/src/public/runtime',()=>({holdingResources:async()=>({write:{prepare:()=>{throw Error('Legacy Maintenance source SQL must not execute');}}})}));
vi.mock('@erpx/platform-runtime-server/public/http',()=>({
  ApiError:class ApiError extends Error{
    constructor(readonly status:number,readonly code:string,message:string){super(message);this.name='ApiError';}
  },
  errorResponse:(error:unknown)=>{
    const value=error as {status?:number;code?:string;message?:string};
    return Response.json({error:{code:value.code??'INTERNAL',message:value.message??'Request failed.'}},{status:value.status??500});
  },
}));
const config=(overrides:Record<string,unknown>={})=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44992',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  ...overrides,
});
const incoming=(overrides:Record<string,string>={})=>new Headers({
  host:'acme.example.com',
  cookie:'__Host-erpx-product=session',
  origin:'https://acme.example.com',
  ...overrides,
});
const actor:NativeMaintenancePageContext={
  userId:'user',holdingId:'h001',holdingSlug:'acme',companyId:'company',
  branchId:null,departmentId:null,assignmentId:'assignment',role:'owner',
  assignmentScope:'holding',scope:{kind:'holding'},
  authority:{revision:7,assignmentVersion:3},modules:['maintenance'],
  iam:{permissions:['records.read','records.write','records.review']},
};
const context={userId:'user',holdingId:'h001',companyId:'company',branchId:null,departmentId:null,
  branchSlug:null,departmentSlug:null,assignmentId:'assignment',assignmentVersion:3,revision:7,
  role:'owner',assignmentScopeKind:'holding',modules:['maintenance'],
  permissions:['records.read','records.write','records.review'],expiresAt:9_007_199_254_740_991};
const work={id:'work',company_id:'company',branch_id:'branch',department_id:null,asset_id:'asset',
  title:'Synthetic work',priority:'normal',status:'in_progress',owner_id:'user',scheduled_at:null,
  downtime_started_at:null,downtime_ended_at:null,blocked_reason:null,completion_evidence:null,
  resulting_condition:null,version:1,created_by:'user',created_at:0,updated_at:0,
  asset_code:'A-1',asset_name:'Asset One',owner_name:'Owner',owner_eligible:1,can_review:1};
const asset={id:'asset',code:'A-1',name:'Asset One',version:1,condition:'good',lifecycle_status:'in_service'};
const workspace={items:[work],assets:[asset],people:[{id:'user',name:'Owner'}],
  nodes:[{id:'branch',kind:'branch',display_name:'Branch',branch_id:null}],canCreate:true};
const event={id:'event-1',work_order_id:'work',version:1,action:'create',actor_id:'user',
  reason:'Synthetic work opened',status:'in_progress',owner_id:'user',scheduled_at:null,
  downtime_started_at:null,downtime_ended_at:null,created_at:0};
const detail={...workspace,work,history:[event],consumptions:[],spares:{stock:[],lots:[]}};
const plan={id:'plan',company_id:'company',branch_id:'branch',department_id:null,asset_id:'asset',
  title:'Synthetic plan',priority:'normal',owner_id:'user',interval_days:30,time_zone:'Asia/Bangkok',
  first_due_local:'2026-11-10T09:00',next_due_local:'2026-11-10T09:00',next_due_at:1_800_000_000_000,
  lead_days:7,status:'draft',version:1,created_by:'user',edited_by:'user',approved_by:null,
  approved_at:null,created_at:0,updated_at:0,asset_code:'A-1',asset_name:'Asset One',
  owner_name:'Owner',owner_eligible:1};
const planDetail={plan,actorId:'user',canWrite:true,canReview:true,assetVersion:1,
  people:[{id:'user',name:'Owner'}],history:[],occurrences:[]};
const ok=(value:unknown)=>new Response(JSON.stringify(value),{status:200,headers:{'content-type':'application/json'}});
const readInput={holdingSlug:'acme',expected:{companyId:'company',assignmentId:'assignment',revision:7,assignmentVersion:3}};

describe('native Maintenance transport',()=>{
 it('forwards the configured Holding, session and current CAS to the workspace read',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:workspace,context}));
  const client=createNativeMaintenanceClient(JSON.parse(config()),transport);
  const result=await client.workspace(incoming(),actor,readInput);
  expect(result.items[0]).toMatchObject({id:'work',asset_code:'A-1',status:'in_progress'});
  const [method,url,headers]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/maintenance');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('x-erpx-context-assignment')).toBe('assignment');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(headers.get('x-erpx-maintenance-presentation')).toBe('owned');
 });

 it('reads work detail, plan list and plan detail with branch selectors',async()=>{
  const scoped={...actor,scope:{kind:'branch' as const,branchSlug:'north'}};
  const transport=vi.fn()
    .mockResolvedValueOnce(ok({data:detail,context:{...context,branchSlug:'north'}}))
    .mockResolvedValueOnce(ok({data:[plan],context:{...context,branchSlug:'north'}}))
    .mockResolvedValueOnce(ok({data:planDetail,context:{...context,branchSlug:'north'}}));
  const client=createNativeMaintenanceClient(JSON.parse(config()),transport);
  const d=await client.detail(incoming(),scoped,{...readInput,id:'work',branchSlug:'north'});
  expect(d.work.id).toBe('work');
  expect(d.history).toHaveLength(1);
  const plans=await client.plans(incoming(),scoped,{...readInput,branchSlug:'north'});
  expect(plans[0]).toMatchObject({id:'plan',asset_code:'A-1'});
  const p=await client.planDetail(incoming(),{...scoped,authority:actor.authority},{...readInput,id:'plan',branchSlug:'north'});
  expect(p.plan.status).toBe('draft');
  expect(transport.mock.calls[0][1].toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/maintenance?id=work');
  expect(transport.mock.calls[1][1].toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/maintenance/plans');
  expect(transport.mock.calls[2][1].toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/maintenance/plans?id=plan');
  expect(transport.mock.calls[0][2].get('x-erpx-workspace-branch')).toBe('north');
  expect(transport.mock.calls.map(([, ,headers])=>headers.get('x-erpx-maintenance-presentation')))
    .toEqual(['owned','owned','owned']);
 });

 it('returns the Rust-owned people and six exact purchase controls',async()=>{
  const control={newWork:false,settleExisting:true,history:true,revision:'a'.repeat(64)};
  const purchases={
    'assets.register':control,'assets.custody':control,'assets.maintenance':control,
    'assets.downtime':control,'assets.preventive':control,'assets.parts-costs':control,
  };
  const people=[{id:'eligible-record-writer',name:'Native owner'}];
  const transport=vi.fn()
   .mockResolvedValueOnce(ok({data:{...workspace,people,purchases},context}))
   .mockResolvedValueOnce(ok({data:{...detail,people,purchases},context}))
   .mockResolvedValueOnce(ok({data:{...planDetail,people,purchases},context}))
   .mockResolvedValueOnce(ok({data:{...workspace,people},context}))
   .mockResolvedValueOnce(ok({data:{...workspace,purchases:{...purchases,unknown:control}},context}))
   .mockResolvedValueOnce(ok({data:{...planDetail,purchases:{
    ...purchases,'assets.preventive':{...control,revision:'invalid'},
   }},context}));
  const client=createNativeMaintenanceClient(JSON.parse(config()),transport);
  const incomingHeaders=incoming({'x-erpx-maintenance-presentation':'forged'});
  expect(await client.workspace(incomingHeaders,actor,readInput)).toEqual({...workspace,people,purchases});
  expect(await client.detail(incomingHeaders,actor,{...readInput,id:'work'})).toEqual({...detail,people,purchases});
  expect(await client.planDetail(incomingHeaders,actor,{...readInput,id:'plan'})).toEqual({...planDetail,people,purchases});
  expect(await client.workspace(incomingHeaders,actor,readInput)).toEqual({...workspace,people});
  await expect(client.workspace(incomingHeaders,actor,readInput))
    .rejects.toMatchObject({code:'NATIVE_MAINTENANCE_RESPONSE_INVALID'});
  await expect(client.planDetail(incomingHeaders,actor,{...readInput,id:'plan'}))
    .rejects.toMatchObject({code:'NATIVE_MAINTENANCE_RESPONSE_INVALID'});
  expect(transport.mock.calls.map(([, ,headers])=>headers.get('x-erpx-maintenance-presentation')))
    .toEqual(Array(6).fill('owned'));
 });

 it('rejects an unconfigured host, a changed context and a malformed response before returning data',async()=>{
  const client=createNativeMaintenanceClient(JSON.parse(config()),vi.fn());
  await expect(client.workspace(incoming({host:'evil.example.com'}),actor,readInput))
    .rejects.toMatchObject({code:'NATIVE_MAINTENANCE_AUTHORITY_INVALID'});
  const changed=createNativeMaintenanceClient(JSON.parse(config()),vi.fn().mockResolvedValue(
    ok({data:workspace,context:{...context,revision:8}}),
  ));
  await expect(changed.workspace(incoming(),actor,readInput))
    .rejects.toMatchObject({code:'NATIVE_MAINTENANCE_CONTEXT_CHANGED'});
  const malformed=createNativeMaintenanceClient(JSON.parse(config()),vi.fn().mockResolvedValue(
    ok({data:{...workspace,items:[{...work,extra:'field'}]},context}),
  ));
  await expect(malformed.workspace(incoming(),actor,readInput))
    .rejects.toMatchObject({code:'NATIVE_MAINTENANCE_RESPONSE_INVALID'});
 });

 it('rejects reserved loopback ports, insecure Holding origins, and malformed config',async()=>{
  expect(()=>createNativeMaintenanceClient(nativeMaintenanceConfiguration(config({privateBaseUrl:'http://127.0.0.1:3100'})),vi.fn())).toThrow();
  expect(()=>createNativeMaintenanceClient(nativeMaintenanceConfiguration(config({privateBaseUrl:'http://10.0.0.1:44992'})),vi.fn())).toThrow();
  expect(()=>createNativeMaintenanceClient(nativeMaintenanceConfiguration(config({
    holdings:[{origin:'http://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  })),vi.fn())).toThrow();
  expect(()=>nativeMaintenanceConfiguration('{not-json')).toThrow();
 });
});

it('preserves package configuration failures from the owned native reads',async()=>{
 const page=await import('../../../modules/assets/ui/src/adapters/server/native-maintenance-page');
 const owned=await vi.importActual<typeof import('../../../modules/assets/ui/src/adapters/server/native-maintenance-owned')>(
  '../../../modules/assets/ui/src/adapters/server/native-maintenance-owned',
 );
 const read=vi.spyOn(page,'nativeMaintenanceWorkspace');
 const workActor=actor as unknown as WorkContext;
 try{
  for(const [code,message] of [
   ['PACKAGE_ENFORCEMENT_CONFIGURATION','Package enforcement is unavailable.'],
   ['PACKAGE_ENFORCEMENT_ENVIRONMENT','Package enforcement is unavailable in this environment.'],
  ]){
   read.mockRejectedValueOnce(new NativeMaintenanceError(code,503,message));
   await expect(owned.ownedMaintenanceWorkspace(workActor,'acme'))
    .rejects.toMatchObject({status:503,code,message});
  }
 }finally{vi.restoreAllMocks();}
});

/** Records source cutover oracle: Maintenance plans and work are read only
 * through the native record_source port; no owner SQL remains in TypeScript. */
describe('Maintenance source-record policy is native-only',()=>{
 const key='ERPX_NATIVE_MAINTENANCE_CONFIG';
 const config=()=>JSON.stringify({privateBaseUrl:'http://127.0.0.1:44992',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'holding'}]});
 const actor={
  userId:'owner',holdingId:'holding',holdingSlug:'acme',companyId:'company',branchId:null,departmentId:null,
  assignmentId:'assignment',role:'owner',assignmentScope:'holding',scope:{kind:'holding'},
  authority:{revision:7,assignmentVersion:3},modules:['maintenance'],iam:{permissions:['records.read']},
 } as unknown as import('@erpx/identity-access-server/public/authorization').WorkContext;
 const context={userId:'owner',holdingId:'holding',companyId:'company',branchId:null,departmentId:null,
  branchSlug:null,departmentSlug:null,assignmentId:'assignment',revision:7,assignmentVersion:3,
  role:'owner',assignmentScopeKind:'holding',modules:['maintenance'],permissions:['records.read']};
 const row=(version=3)=>({id:'source',company_id:'company',branch_id:null,department_id:null,version,title:'Synthetic maintenance source',status:'active'});
 const payload=(kind:'maintenance_plan'|'maintenance_work',value:unknown)=>new Response(JSON.stringify({data:kind==='maintenance_plan'?{plan:value}:{work:value},context}),{status:200,headers:{'content-type':'application/json'}});
 const policy=async()=>await import('../../../modules/records/server/src/adapters/source-record-policy');
 let fetchSpy:ReturnType<typeof vi.spyOn>;
 beforeEach(()=>{vi.stubEnv(key,config());});
 it('reads plan and work sources from the native owner with no TypeScript SQL',async()=>{
  fetchSpy=vi.spyOn(globalThis,'fetch').mockImplementation(async(input)=>{
   const url=String(input);
   return payload(url.includes('/maintenance/plans')?'maintenance_plan':'maintenance_work',row());
  });
  try{
   const p=await policy();
   const plan=await p.readSourceRecord(actor,{kind:'maintenance_plan',id:'source',version:3});
   expect(plan).toMatchObject({id:'source',version:3,title:'Synthetic maintenance source',status:'active'});
   const work=await p.readSourceRecord(actor,{kind:'maintenance_work',id:'source'});
   expect(work).toMatchObject({id:'source',version:3});
   expect(fetchSpy).toHaveBeenCalledTimes(2);
   expect(String(fetchSpy.mock.calls[0][0])).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/maintenance/plans?id=source');
   expect(String(fetchSpy.mock.calls[1][0])).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/maintenance?id=source');
  }finally{fetchSpy.mockRestore();vi.unstubAllEnvs();}
 });
 it('fails closed for same-unit callers and source guards',async()=>{
  fetchSpy=vi.spyOn(globalThis,'fetch');
  try{
   const p=await policy(),db={prepare:vi.fn()} as unknown as import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase;
   for(const kind of ['maintenance_plan','maintenance_work'] as const){
    await expect(p.readSourceRecord(actor,{kind,id:'source'},db)).rejects.toMatchObject({status:503,code:'MAINTENANCE_RECORD_SOURCE_NATIVE_UNIT_REQUIRED'});
    await expect(p.sourceRecordGuards(db,actor,'key',{kind,id:'source',version:3,href:'/maintenance/'} as never)).rejects.toMatchObject({status:503,code:'MAINTENANCE_RECORD_SOURCE_NATIVE_UNIT_REQUIRED'});
   }
   expect(fetchSpy).not.toHaveBeenCalled();
  }finally{fetchSpy.mockRestore();vi.unstubAllEnvs();}
 });
 it('masks 403/404, preserves version conflicts and fails closed without configuration',async()=>{
  const p=await policy();
  try{
   for(const status of [403,404]){
    fetchSpy=vi.spyOn(globalThis,'fetch').mockResolvedValue(new Response('{}',{status}));
    expect(await p.visibleSourceRecord(actor,{kind:'maintenance_plan',id:'source'})).toBeNull();
    fetchSpy.mockRestore();
   }
   fetchSpy=vi.spyOn(globalThis,'fetch').mockResolvedValue(payload('maintenance_plan',row(2)));
   await expect(p.readSourceRecord(actor,{kind:'maintenance_plan',id:'source',version:3})).rejects.toMatchObject({status:409,code:'SOURCE_RECORD_CHANGED'});
   fetchSpy.mockRestore();
   vi.unstubAllEnvs();delete process.env[key];
   await expect(p.readSourceRecord(actor,{kind:'maintenance_plan',id:'source'})).rejects.toMatchObject({status:503,code:'MAINTENANCE_RECORD_SOURCE_NATIVE_UNAVAILABLE'});
  }finally{fetchSpy?.mockRestore();vi.unstubAllEnvs();}
 });
});

/** Preventive read-tail oracle. The eight TypeScript SELECTs were removed;
 * plan list/detail now come from the mounted native `/maintenance/plans` read.
 * These cases own the work-item derivation and closed failure policy that the
 * retired repository SQL exercised, with no owner SQL available to fall back
 * to (a `prepare` that throws proves no SELECT is built). */
describe('native preventive-plan read transport',()=>{
 const key='ERPX_NATIVE_MAINTENANCE_CONFIG';
 const cfg=()=>JSON.stringify({privateBaseUrl:'http://127.0.0.1:44992',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'holding'}]});
 const actor={
  userId:'user',holdingId:'holding',holdingSlug:'acme',companyId:'company',branchId:null,departmentId:null,
  assignmentId:'assignment',role:'owner',assignmentScope:'holding',scope:{kind:'holding'},
  authority:{revision:7,assignmentVersion:3,sessionId:'session'},modules:['maintenance'],
  iam:{permissions:['records.read','records.write','records.review']},
 } as unknown as import('@erpx/identity-access-server/public/authorization').WorkContext;
 const context={companyId:'company',assignmentId:'assignment',revision:7,assignmentVersion:3,permissions:['records.read','records.write','records.review']};
 const duePlan={...plan,status:'active',version:2,next_due_at:Date.now()-1000,owner_id:'user',owner_eligible:1};
 const ineligible={...plan,id:'ineligible',status:'active',version:1,next_due_at:Date.now()-1000,owner_id:'other',owner_eligible:0};
 const cancelled={...plan,id:'cancelled',status:'cancelled',version:3,owner_id:'user',owner_eligible:1};
 const detailPayload={plan:duePlan,actorId:'user',canWrite:true,canReview:true,assetVersion:1,people:[{id:'user',name:'Owner'}],history:[],occurrences:[]};
 const okJson=(data:unknown)=>new Response(JSON.stringify({data,context}),{status:200,headers:{'content-type':'application/json'}});
 const load=()=>import('../../../modules/maintenance/server/src/adapters/native-preventive-read');
 let spy:ReturnType<typeof vi.spyOn>;
 beforeEach(()=>{vi.stubEnv(key,cfg());});
 afterEach(()=>{vi.unstubAllEnvs();vi.restoreAllMocks();});

 it('derives work items from the mounted plan list and never builds owner SQL',async()=>{
  spy=vi.spyOn(globalThis,'fetch').mockResolvedValue(okJson([duePlan,ineligible,cancelled]));
  const {preventivePlanWork}=await load();
  const db={prepare:vi.fn(()=>{throw Error('preventive read must not build SQL');})} as unknown as import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase;
  const items=await preventivePlanWork(actor);
  expect(items.find(i=>i.id==='plan')).toMatchObject({queue:'todo',canAct:true,type:'maintenance_plan',blocker:null});
  expect(items.find(i=>i.id==='ineligible')).toMatchObject({blocker:expect.stringContaining('no longer eligible')});
  expect(items.find(i=>i.id==='cancelled')).toMatchObject({queue:'completed',canAct:false});
  expect(String(spy.mock.calls[0][0])).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/maintenance/plans');
  expect(db.prepare).not.toHaveBeenCalled();
 });

 it('reads plan detail by id from the native route for notification existence checks',async()=>{
  spy=vi.spyOn(globalThis,'fetch').mockResolvedValue(okJson(detailPayload));
  const {preventivePlanDetail}=await load();
  const detail=await preventivePlanDetail(actor,'plan');
  expect(detail.plan).toMatchObject({id:'plan',status:'active',version:2});
  const url=new URL(String(spy.mock.calls[0][0]));
  expect(url.pathname).toBe('/api/v1/holdings/acme/maintenance/plans');
  expect(url.searchParams.get('id')).toBe('plan');
 });

 it('fails closed for missing config, 403/404 and a changed context',async()=>{
  const {preventivePlanDetail,preventivePlanWork}=await load();
  vi.unstubAllEnvs();delete process.env[key];
  await expect(preventivePlanDetail(actor,'plan')).rejects.toMatchObject({status:503,code:'NATIVE_MAINTENANCE_UNAVAILABLE'});
  expect(await preventivePlanWork(actor)).toEqual([]);
  vi.stubEnv(key,cfg());
  spy=vi.spyOn(globalThis,'fetch').mockResolvedValue(new Response('{}',{status:404}));
  await expect(preventivePlanDetail(actor,'plan')).rejects.toMatchObject({status:404,code:'MAINTENANCE_PLAN_NOT_FOUND'});
  spy.mockResolvedValue(new Response(JSON.stringify({data:detailPayload,context:{...context,revision:8}}),{status:200,headers:{'content-type':'application/json'}}));
  await expect(preventivePlanDetail(actor,'plan')).rejects.toMatchObject({status:409,code:'WORK_CONTEXT_CHANGED'});
 });

 it('keeps every preventive read module SQL-free and both consumers on the native surface',async()=>{
  const {readFileSync}=await import('node:fs');
  const root='../../../';
  const native=[
   'modules/maintenance/server/src/adapters/native-preventive-read.ts',
  ];
  for(const path of native){
   expect(readFileSync(new URL(`${root}${path}`,import.meta.url),'utf8')).not.toMatch(/\b(?:SELECT|INSERT|UPDATE|DELETE)\b/i);
  }
  for(const path of [
   'modules/maintenance/server/src/public/native-preventive-read.ts',
   'modules/maintenance/server/src/public/maintenance-preventive.ts',
  ]){
   expect(()=>readFileSync(new URL(`${root}${path}`,import.meta.url))).toThrow();
  }
  expect(()=>readFileSync(new URL(`${root}modules/maintenance/server/src/adapters/preventive-plan.ts`,import.meta.url))).toThrow();
  expect(()=>readFileSync(new URL(`${root}modules/maintenance/server/src/application/preventive-plan.ts`,import.meta.url))).toThrow();
  expect(()=>readFileSync(new URL(`${root}modules/maintenance/server/src/domain/preventive-plan.ts`,import.meta.url))).toThrow();
  expect(()=>readFileSync(new URL(`${root}modules/maintenance/server/src/domain/recurrence.ts`,import.meta.url))).toThrow();
  const workItems=readFileSync(new URL(`${root}modules/work-projection/server/src/adapters/work-items.ts`,import.meta.url),'utf8');
  expect(workItems).toContain('adapters/native-preventive-read');
  expect(workItems).toContain('preventivePlanWork(actor)');
  const staff=readFileSync(new URL(`${root}modules/collaboration/server/src/adapters/staff-notifications.ts`,import.meta.url),'utf8');
  expect(staff).toContain('preventivePlanDetail:');
  expect(staff).toContain('adapters/native-preventive-read');
 });
});

/** The downtime-evidence transport is a strict projection of the native GET:
 * it forwards only bounded query facts, rechecks the current context and never
 * builds owner SQL or falls back to the retained TypeScript reader. */
describe('retired TS downtime-evidence transport',()=>{
 it('retires both TS modules; the Rust downtime-evidence route and work plan own the read',async()=>{
  const {readFile}=await import('node:fs/promises');
  const adapters=new URL('../../../modules/maintenance/server/src/adapters/',import.meta.url);
  const pub=new URL('../../../modules/maintenance/server/src/public/',import.meta.url);
  for(const file of [new URL('native-downtime-evidence.ts',adapters),new URL('native-downtime-evidence.ts',pub)]){
   await expect(readFile(file,'utf8')).rejects.toThrow();
  }
  const http=await readFile(new URL('http.rs',adapters),'utf8');
  expect(http).toContain('/api/v1/holdings/{holding_slug}/maintenance/downtime-evidence');
  const sql=await readFile(new URL('native_read_sql.rs',adapters),'utf8');
  expect(sql).toContain('"maintenance_rd_work_downtime"');
 });
});

/** Native oracle for the Maintenance finance lineage source. The debit and
 * credit journal-line balance witnesses are one owner-fixed statement in the
 * Rust registry (`maintenance_rd_finance_journal_sources`, zero binds); the
 * TS module only plans that kind, so no TS composition remains to single-source. */
describe('Maintenance finance record source fixed SQL',()=>{
 const file='../../../modules/maintenance/server/src/adapters/finance-record-sources.ts';
 it('plans both journal-line balance witnesses through the native registry',async()=>{
  const {readFile}=await import('node:fs/promises');
  const source=await readFile(new URL(file,import.meta.url),'utf8');
  expect(source).toContain('maintenancePlan("maintenance_rd_finance_journal_sources", [], \'read\', route)');
  expect(source).toContain('maintenanceLockEffect(database,"maintenance_lk_finance_sources",[])');
  expect(source).not.toContain('const journalLineSum=');
  expect(source).not.toContain('subqueryHead');
  expect(source.match(/SELECT/g)).toBeNull();
  const {maintenanceFinanceJournalSourceStatement}=await import('../../../modules/maintenance/server/src/adapters/finance-record-sources');
  expect(typeof maintenanceFinanceJournalSourceStatement).toBe('function');
  const sql=await readFile(new URL('../../../modules/maintenance/server/src/adapters/native_read_sql.rs',import.meta.url),'utf8');
  expect(sql).toContain('(SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=consumption.value_minor');
  expect(sql).toContain('(SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=consumption.value_minor');
  expect(sql).toContain("WHERE consumption.source_kind='maintenance' AND consumption.source_version<=work.version AND consumption.quantity_milli>0 AND consumption.value_minor>0");
 });
});


/** Package settlement delegates the facts read and lock to the native
 * Maintenance registry; the TS Work/Plan source images are retired and the
 * Rust package-facts statement owns them. */
describe('Maintenance package settlement native cutover',()=>{
 const file='../../../modules/maintenance/server/src/adapters/package-obligations.ts';
 it('moves the local facts read to a plan kind and retires the TS source images',async()=>{
  const {readFile}=await import('node:fs/promises');
  const source=await readFile(new URL(file,import.meta.url),'utf8');
  expect(source).toContain('maintenance_rd_package_facts');
  expect(source).toContain('executeNativeAll<{kind:string;id:string;version:number;state:string;pending:boolean}>');
  expect(source).toContain('maintenancePlan("maintenance_rd_package_facts"');
  expect(source).not.toContain('database.prepare(`WITH scope');
  expect(source).not.toContain('LOCK TABLE');
  expect(source).toContain('executeNativeRun(database,await maintenancePlan("maintenance_lk_package_sources",[],\'lock\',{companyId}))');
  expect(source).not.toContain('maintenancePackageSettlementSources');
  expect(source).not.toContain('ownerSourceSql');
  expect(source).not.toContain('aliasRowsSql');
  const sql=await readFile(new URL('../../../modules/maintenance/server/src/adapters/native_read_sql.rs',import.meta.url),'utf8');
  expect(sql).toContain("SELECT work.*,COALESCE(asset.source_valid AND asset.branch_id=work.branch_id AND asset.department_id IS NOT DISTINCT FROM work.department_id,false) source_valid FROM maintenance_work_orders work LEFT JOIN");
  expect(sql).toContain("SELECT plan.*,COALESCE(asset.source_valid AND asset.branch_id=plan.branch_id AND asset.department_id IS NOT DISTINCT FROM plan.department_id,false) source_valid FROM maintenance_preventive_plans plan LEFT JOIN");
  expect(sql).toContain('maintenance_preventive_occurrences');
  expect(sql).toContain('maintenance_work_events');
 });
});

/** The Work repository, attachment image and attachment guard/step are native
 * plans now; the retained synchronous cross-owner builders carry the only TS
 * SQL left in this owner. */
describe('Maintenance native read and guard plans',()=>{
 const dir='../../../modules/maintenance/server/src/adapters/';
 it('moves every Work repository statement to a closed plan kind',async()=>{
  const {readFile}=await import('node:fs/promises');
  const source=await readFile(new URL(`${dir}work.ts`,import.meta.url),'utf8');
  expect(source.match(/SELECT/g)).toBeNull();
  expect(source).not.toContain('.prepare(');
  for(const kind of ['maintenance_rd_work_items','maintenance_rd_work_assets','maintenance_rd_work_consumptions','maintenance_rd_work_history','maintenance_rd_work_downtime']){
   expect(source).toContain(kind);
  }
  expect(source).toContain("executeNativeAll<Work>(write,await maintenancePlan('maintenance_rd_work_items',[a.userId,...args(a)],'read',a))");
  expect(source).toContain("executeNativeAll<MaintenanceDowntimeEvidenceRow>(write,await maintenancePlan('maintenance_rd_work_downtime',values,'read',a))");
  expect(source).toContain('input.query||null');
  expect(source).toContain('input.cursor?.endedAt??null');
  expect(source).toContain('input.cursor?.id??null');
  expect(source).toContain('input.recordId||null');
  expect(source).not.toContain('workAssetSource');
  expect(source).not.toContain('projectionRowScan');
  expect(source).not.toMatch(/LOCK\s+TABLE|INSERT\s+INTO|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
 });
 it('moves the attachment image and service guard/step to native plans',async()=>{
  const {readFile}=await import('node:fs/promises');
  const image=await readFile(new URL(`${dir}attachment-read-sources.ts`,import.meta.url),'utf8');
  const service=await readFile(new URL(`${dir}attachments-service-facts.ts`,import.meta.url),'utf8');
  const operational=await readFile(new URL(`${dir}attachments-operational-facts.ts`,import.meta.url),'utf8');
  expect(image).not.toMatch(/SELECT|jsonb_build_object|\.prepare\(/);
  expect(image).toContain('maintenance_rd_attachment_image');
  expect(image).toContain('executeNativeFirst<string>');
  expect(image).toContain('maintenancePlan(');
  expect(service).not.toMatch(/UPDATE|EXISTS\(SELECT|\.prepare\(/);
  expect(service).toContain('maintenance_gd_attachment_work');
  expect(service).toContain('maintenance_wr_attachment_work_version');
  expect(service).toContain('maintenanceGuard(');
  expect(service).toContain('maintenanceWrite(');
  expect(operational).not.toMatch(/UPDATE|EXISTS\(SELECT|\.prepare\(/);
  expect(operational).toContain('versionGuard:');
  expect(operational).toContain('return null;');
 });
 it('keeps the three native cross-owner lock descriptors explicit',async()=>{
  const {readFile}=await import('node:fs/promises');
  const settlement=await readFile(new URL(`${dir}asset-settlement-refs.ts`,import.meta.url),'utf8');
  const finance=await readFile(new URL(`${dir}finance-record-sources.ts`,import.meta.url),'utf8');
  const purchase=await readFile(new URL(`${dir}purchase-sources.ts`,import.meta.url),'utf8');
  expect(settlement).toContain('maintenanceLockEffect(database,"maintenance_lk_settlement_refs",[])');
  expect(finance).toContain('maintenanceLockEffect(database,"maintenance_lk_finance_sources",[])');
  expect(purchase).toContain('maintenanceLockEffect(database,"maintenance_lk_purchase_sources",[])');
  const assetsPurchases=await readFile(new URL('../../../modules/assets/server/src/adapters/purchases.ts',import.meta.url),'utf8');
  const assetsObligations=await readFile(new URL('../../../modules/assets/server/src/adapters/package-obligations.ts',import.meta.url),'utf8');
  const finances=await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts',import.meta.url),'utf8');
  expect(assetsPurchases).toContain('maintenancePurchaseSourceReadLocks');
  expect(assetsObligations).toContain('maintenanceAssetSettlementRefReadLocks');
  expect(assetsObligations).toContain('executeWithNativeEffects');
  expect(finances).toContain('maintenanceFinanceSourceReadLocks');
 });
 it('keeps the Rust-owned read-head contract after the TS renderers retire',async()=>{
  const {readFile}=await import('node:fs/promises');
  const contract=JSON.parse(await readFile(new URL(`${dir}read-head-sources.json`,import.meta.url),'utf8')) as Record<string,string>;
  expect(contract).toEqual({
   projectionHead:'SELECT {fields} FROM ({source}) {alias} {tail}',
   existsGuard:'EXISTS(SELECT 1 FROM {source} WHERE ',
   subqueryHead:'(SELECT {body})',
   aliasRows:'SELECT {alias}.*{tail}',
   settlementRef:'SELECT {columns} FROM {source}{tail}',
   recordImage:'SELECT jsonb_build_object({fields})::text image{source}',
  });
  const calendar=await readFile(new URL(`${dir}calendar-maintenance-facts.ts`,import.meta.url),'utf8');
  const executive=await readFile(new URL(`${dir}executive-metric-projections.ts`,import.meta.url),'utf8');
  expect(calendar).toContain('maintenance_rd_calendar_facts_true');
  expect(calendar).toContain('maintenancePlan');
  expect(executive).toContain('maintenance_rd_exec_metric_open_work_orders_open_default');
  expect(executive).toContain('maintenancePlan');
 });
 it('retirement:ts-statements stays strictly below the pre-cutover baseline',async()=>{
  const {readdirSync,readFileSync}=await import('node:fs');
  const {resolve}=await import('node:path');
  let total=0;
  const srcRoot=resolve(__dirname,'../../../modules/maintenance/server/src');
  const walk=(d:string)=>{
   for(const entry of readdirSync(d,{withFileTypes:true})){
    const p=resolve(d,entry.name);
    if(entry.isDirectory())walk(p);
    else if(entry.name.endsWith('.ts'))total+=(readFileSync(p,'utf8').match(/SELECT/g)??[]).length;
   }
  };
  walk(srcRoot);
  expect(total).toBe(0);
  expect(total).toBeLessThan(18);
 });
});

/** The Calendar in-list scope witness and the Finance journal-line balance sums
 * were byte-identical through the one owner-local parenthesized subquery head.
 * Both statements now live in the Rust registry (byte-identical, pinned there);
 * TS keeps no composed copy and no subqueryHead import. The TS renderer
 * (projection-lookup.ts) and its contract loader (read-head-sources.ts) are
 * retired in r23: the Rust render_subquery port and the registry statements
 * are the sole remaining heads. */
describe('Maintenance parenthesized subquery head reuse fixed SQL',()=>{
 const dir='../../../modules/maintenance/server/src/adapters/';
 const inListHead='(SELECT jsonb_array_elements_text(?::jsonb))';
 const debitHead='(SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)';
 it('retires the TS subquery renderer; both heads stay byte-identical in the Rust registry',async()=>{
  const {createHash}=await import('node:crypto');
  const sha=(s:string)=>createHash('sha256').update(s).digest('hex');
  expect(sha(inListHead)).toBe('7b5aaea382b10517a1d91b8fd08c077e1f00ecbefe55766dc786a21db2465e03');
  expect(sha(debitHead)).toBe('4a0e186c481285cb5e5ab500d46ce481a14b3e8458cc74655496e4953959a93e');
  const {readFile}=await import('node:fs/promises');
  await expect(readFile(new URL(`${dir}projection-lookup.ts`,import.meta.url),'utf8')).rejects.toMatchObject({code:'ENOENT'});
  await expect(readFile(new URL(`${dir}read-head-sources.ts`,import.meta.url),'utf8')).rejects.toMatchObject({code:'ENOENT'});
  const sql=await readFile(new URL(`${dir}native_read_sql.rs`,import.meta.url),'utf8');
  expect(sql).toContain(inListHead);
  expect(sql).toContain(`${debitHead}=consumption.value_minor`);
  const head=await readFile(new URL(`${dir}read_head.rs`,import.meta.url),'utf8');
  expect(head).toContain('pub fn render_subquery(body: &str)');
  expect(head).toContain('"(SELECT {body})"');
 });
  it('plans the true-predicate Calendar statement through the native registry',async()=>{
   // The byte-identical statement (census sha256 58dc6028... for the true shape,
   // 1653 bytes) now lives in the Rust registry pinned by its byte-length test;
   // the TS contract is the closed kind plus the retired bind order.
   const {calendarMaintenanceMaintenanceFacts}=await import('../../../modules/maintenance/server/src/adapters/calendar-maintenance-facts');
   const binds=['c',null,null,null,null,'',0,0,'mine','','',null,null,'','',1];
   vi.stubEnv('ERPX_NATIVE_MAINTENANCE_CONFIG',planConfig);
   const fetchSpy=vi.spyOn(globalThis,'fetch').mockResolvedValue(planOk('SELECT 1',binds,'read'));
   try{
    const {seen,database}=planDb();
    const rows=await calendarMaintenanceMaintenanceFacts(database as never).read1({value1:'c',value2:null,value3:null,value4:'',value5:0,value6:0,value7:'mine',value8:'',value9:null,value10:'',value11:1});
    expect(rows).toEqual([{id:'row'}]);
    expect(seen).toEqual([{sql:'SELECT 1',values:binds,method:'all'}]);
    const [,init]=fetchSpy.mock.calls[0] as [URL,RequestInit];
    expect(JSON.parse(String(init.body))).toEqual({kind:'maintenance_rd_calendar_facts_true',values:binds});
   } finally { fetchSpy.mockRestore(); vi.unstubAllEnvs(); }
  });
 it('keeps the Finance journal source byte-identical in the native registry',async()=>{
  const {readFileSync}=await import('node:fs');
  const finance=readFileSync(new URL(`${dir}finance-record-sources.ts`,import.meta.url),'utf8');
  expect(finance).toContain('maintenancePlan("maintenance_rd_finance_journal_sources", [], \'read\', route)');
  expect(finance.match(/SELECT/g)).toBeNull();
  // The byte-identical statement (sha256 2cedd9f3...) is pinned in the Rust
  // registry test; TS only plans the closed kind with zero binds.
  const sql=readFileSync(new URL(`${dir}native_read_sql.rs`,import.meta.url),'utf8');
  expect(sql).toContain(`${debitHead}=consumption.value_minor`);
  expect(sql).toContain('(SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=consumption.value_minor');
  expect(sql).toContain('2cedd9f3f0a17c66a377638267556278a60c0c79c695f3dd7dde751097d539cc');
 });
 it('leaves both native-planned callers inline-copy-free',async()=>{
  const {readFileSync}=await import('node:fs');
  // r23: the shared TS renderer is retired; neither caller imports a head.
  expect(()=>readFileSync(new URL(`${dir}projection-lookup.ts`,import.meta.url),'utf8')).toThrow();
  const calendar=readFileSync(new URL(`${dir}calendar-maintenance-facts.ts`,import.meta.url),'utf8');
  const finance=readFileSync(new URL(`${dir}finance-record-sources.ts`,import.meta.url),'utf8');
  expect(calendar).toContain('maintenance_rd_calendar_facts_true');
  expect(calendar).toContain('maintenancePlan');
  expect(calendar.match(/SELECT/g)).toBeNull();
  expect(calendar).not.toContain('subqueryHead');
  expect(finance).toContain('maintenancePlan("maintenance_rd_finance_journal_sources", [], \'read\', route)');
  expect(finance).not.toContain('subqueryHead');
  expect(finance).not.toContain('journalLineSum');
  expect(finance.match(/SELECT/g)).toBeNull();
  for(const text of [calendar,finance]){
   expect(text).not.toMatch(/INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
  }
  expect(calendar).not.toContain('LOCK TABLE');
  expect(finance).toContain('maintenanceLockEffect(database,"maintenance_lk_finance_sources",[])');
 });
});

it('retires all six Next Maintenance and Plans route files', async () => {
  const { access } = await import('node:fs/promises');
  const roots = ['apps/assets/src/app', 'apps/compat/src/app', 'modules/assets/ui/src/routes'];
  for (const root of roots) {
    for (const route of ['maintenance', 'maintenance/plans']) {
      await expect(access(new URL(`../../../${root}/api/v1/holdings/[holdingSlug]/${route}/route.ts`, import.meta.url)))
        .rejects.toMatchObject({ code: 'ENOENT' });
    }
  }
});

const planWorkflow=vi.hoisted(()=>({assertionPlan:vi.fn()}));
vi.mock('@erpx/workflow-server/public/command-assertions',async(importOriginal)=>{
 const actual=await importOriginal<typeof import('@erpx/workflow-server/public/command-assertions')>();
 return {...actual,assertionPlan:planWorkflow.assertionPlan};
});

const planConfig=JSON.stringify({
 privateBaseUrl:'http://127.0.0.1:44992',
 timeoutMs:1000,
 holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
});
const planOk=(sql:string,values:unknown[],kind:'read'|'guard'|'write'|'lock')=>new Response(JSON.stringify({
 data:{statements:[{sql,values,class:kind}]},
}),{status:200,headers:{'content-type':'application/json'}});
const planDb=()=>{
 const seen:{sql:string;values:unknown[];method:string}[]=[];
 const statement=(sql:string)=>({
  bind(...values:unknown[]){
   const entry={sql,values,method:'bind'};
   return {
    first(){seen.push({...entry,method:'first'});return Promise.resolve(null);},
    all(){seen.push({...entry,method:'all'});return Promise.resolve({results:[{id:'row'}]});},
    run(){seen.push({...entry,method:'run'});return Promise.resolve({results:[],success:true,meta:{changes:1,duration:0}});},
    raw(){seen.push({...entry,method:'raw'});return Promise.resolve([]);},
   };
  },
 });
 return {seen,database:{prepare:statement} as never};
};

describe('native Maintenance plan transport',()=>{
 let planFetch:ReturnType<typeof vi.spyOn>;
 beforeEach(()=>{vi.stubEnv('ERPX_NATIVE_MAINTENANCE_CONFIG',planConfig);planWorkflow.assertionPlan.mockReset();});
 afterEach(()=>{vi.unstubAllEnvs();planFetch?.mockRestore();});

 it('executes an owner-planned read with the registered SQL and values',async()=>{
  const sql='SELECT * FROM maintenance_work_events WHERE work_order_id=? ORDER BY version';
  planFetch=vi.spyOn(globalThis,'fetch').mockResolvedValue(planOk(sql,['work-1'],'read'));
  const {maintenancePlan}=await import('../../../modules/maintenance/server/src/adapters/finance-record-sources');
  const {executeNativeAll}=await import('@erpx/platform-runtime-server/public/native-plan');
  const {seen,database}=planDb();
  const result=await executeNativeAll(database as never, await maintenancePlan('maintenance_rd_work_history',['work-1'],'read',{companyId:'company'}));
  expect(result.results).toEqual([{id:'row'}]);
  expect(seen).toEqual([{sql,values:['work-1'],method:'all'}]);
  const [url,init]=planFetch.mock.calls[0] as [URL,RequestInit];
  expect(url.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/maintenance/command-plan');
  expect(JSON.parse(String(init.body))).toMatchObject({kind:'maintenance_rd_work_history',values:['work-1']});
  expect(new Headers(init.headers).get('host')).toBe('acme.example.com');
  expect(new Headers(init.headers).get('x-erpx-context-company')).toBe('company');
 });

 it('executes an owner-planned single-row read and lock on the caller unit',async()=>{
  const readSql='SELECT id FROM maintenance_work_orders WHERE id=? AND company_id=?';
  const lockSql='LOCK TABLE maintenance_work_orders IN SHARE MODE';
  planFetch=vi.spyOn(globalThis,'fetch')
   .mockResolvedValueOnce(planOk(readSql,['work-1','company'],'read'))
   .mockResolvedValueOnce(planOk(lockSql,[],'lock'));
  const {maintenancePlan}=await import('../../../modules/maintenance/server/src/adapters/finance-record-sources');
  const {executeNativeFirst,executeNativeRun}=await import('@erpx/platform-runtime-server/public/native-plan');
  const {seen,database}=planDb();
  await executeNativeFirst(database as never, await maintenancePlan('maintenance_rd_attachment_image',['work-1','company'],'read',{companyId:'company'}),'image');
  await executeNativeRun(database as never, await maintenancePlan('maintenance_lk_package_sources',[],'lock',{companyId:'company'}));
  expect(seen).toEqual([
   {sql:readSql,values:['work-1','company'],method:'first'},
   {sql:lockSql,values:[],method:'run'},
  ]);
 });

 it('delegates sync guards and writes to the owner plan at execution time',async()=>{
  const guardSql='EXISTS(SELECT 1 FROM maintenance_work_orders WHERE id=? AND company_id=? AND version=?)';
  const writeSql='UPDATE maintenance_work_orders SET version=version+1,updated_at=? WHERE id=? AND version=?';
  planFetch=vi.spyOn(globalThis,'fetch')
   .mockResolvedValueOnce(planOk(guardSql,['work-1','company',3],'guard'))
   .mockResolvedValueOnce(planOk(writeSql,[1000,'work-1',3],'write'));
  planWorkflow.assertionPlan.mockReturnValue({withContext:()=>({run:vi.fn().mockResolvedValue({results:[],success:true,meta:{changes:1,duration:0}})})});
  const {maintenanceGuard,maintenanceWrite}=await import('../../../modules/maintenance/server/src/adapters/finance-record-sources');
  const {seen,database}=planDb();
  const guard=maintenanceGuard(database as never,'key','attachment-owner-0','maintenance_gd_attachment_work',['work-1','company',3],{companyId:'company'}) as unknown as {withContext(context:unknown):{run():Promise<unknown>}};
  await guard.withContext({db:database,companyId:'company'}).run();
  expect(planWorkflow.assertionPlan).toHaveBeenCalledWith(database,'key','attachment-owner-0',{sql:guardSql,values:['work-1','company',3]});
  const write=maintenanceWrite(database as never,'maintenance_wr_attachment_work_version',[1000,'work-1',3],{companyId:'company'}) as unknown as {withContext(context:unknown):{run():Promise<unknown>}};
  await write.withContext({db:database,companyId:'company'}).run();
  expect(seen).toEqual([{sql:writeSql,values:[1000,'work-1',3],method:'run'}]);
 });

 it('fails closed before execution for missing config, wrong binds and substituted values',async()=>{
  const {maintenancePlan}=await import('../../../modules/maintenance/server/src/adapters/finance-record-sources');
  await expect(maintenancePlan('maintenance_rd_work_history',[],'read')).rejects.toMatchObject({status:422,code:'MAINTENANCE_PLAN_BINDS_INVALID'});
  await expect(maintenancePlan('maintenance_rd_work_items',['user'],'read')).rejects.toMatchObject({status:422});
  planFetch=vi.spyOn(globalThis,'fetch').mockResolvedValue(planOk('SELECT 1',['other'],'read'));
  await expect(maintenancePlan('maintenance_rd_work_history',['work-1'],'read')).rejects.toMatchObject({status:503,code:'NATIVE_MAINTENANCE_PLAN_UNAVAILABLE'});
  planFetch.mockResolvedValue(new Response('{}',{status:422}));
  await expect(maintenancePlan('maintenance_rd_work_history',['work-1'],'read')).rejects.toMatchObject({status:422});
  vi.unstubAllEnvs();
  delete process.env.ERPX_NATIVE_MAINTENANCE_CONFIG;
  await expect(maintenancePlan('maintenance_rd_work_history',['work-1'],'read')).rejects.toMatchObject({status:503,code:'NATIVE_MAINTENANCE_PLAN_UNAVAILABLE'});
 });

 it('executes the three cross-owner lock getters with byte-identical LK SQL (retire.maintenance.lock-getters)',async()=>{
  const sqls:Record<string,string>={
   maintenance_lk_purchase_sources:'LOCK TABLE maintenance_work_orders,maintenance_preventive_plans,maintenance_preventive_occurrences IN SHARE ROW EXCLUSIVE MODE',
   maintenance_lk_finance_sources:'LOCK TABLE operational_inventory_consumptions,maintenance_work_orders,operational_assets IN SHARE MODE',
   maintenance_lk_settlement_refs:'LOCK TABLE maintenance_work_orders,maintenance_preventive_plans IN SHARE MODE',
  };
  planFetch=vi.spyOn(globalThis,'fetch').mockImplementation(async(_url,init)=>{
   const body=JSON.parse(String(init?.body)) as {kind:string};
   return planOk(sqls[body.kind]??'',[],'lock');
  });
  const {maintenancePurchaseSourceReadLocks}=await import('../../../modules/maintenance/server/src/adapters/purchase-sources');
  const {maintenanceFinanceSourceReadLocks}=await import('../../../modules/maintenance/server/src/adapters/finance-record-sources');
  const {maintenanceAssetSettlementRefReadLocks}=await import('../../../modules/maintenance/server/src/adapters/asset-settlement-refs');
  const runs:[typeof maintenancePurchaseSourceReadLocks,string][]=[
   [maintenancePurchaseSourceReadLocks,'maintenance_lk_purchase_sources'],
   [maintenanceFinanceSourceReadLocks,'maintenance_lk_finance_sources'],
   [maintenanceAssetSettlementRefReadLocks,'maintenance_lk_settlement_refs'],
  ];
  for(const [getter,kind] of runs){
   const {seen,database}=planDb();
   const descriptor=getter(database as never)[0] as unknown as {
    __nativeWrite?:boolean;sql?:unknown;
    run():Promise<unknown>;withContext(next:unknown):unknown;bind(...values:unknown[]):unknown;
   };
   // Descriptor shape: executable at its list position via an effects
   // runner, never a real Statement for database.batch to accept.
   expect(descriptor.__nativeWrite).toBe(true);
   expect(typeof descriptor.sql).not.toBe('string');
   expect(typeof descriptor.run).toBe('function');
   expect(typeof descriptor.withContext).toBe('function');
   expect(typeof descriptor.bind).toBe('function');
   await descriptor.run();
   expect(seen).toEqual([{sql:sqls[kind],values:[],method:'run'}]);
  }
  expect((planFetch.mock.calls as [URL,RequestInit][]).map(([,init])=>JSON.parse(String(init.body)))).toEqual([
   {kind:'maintenance_lk_purchase_sources',values:[]},
   {kind:'maintenance_lk_finance_sources',values:[]},
   {kind:'maintenance_lk_settlement_refs',values:[]},
  ]);
 });

 it('pins routed lock consumers with no remaining direct-batch blocker',async()=>{
  const {readFile}=await import('node:fs/promises');
  const read=async(path:string)=>readFile(new URL(`../../../${path}`,import.meta.url),'utf8');
  const obligations=await read('modules/assets/server/src/adapters/package-obligations.ts');
  expect(obligations).toContain('executeWithNativeEffects');
  expect(obligations).toContain('maintenanceAssetSettlementRefReadLocks(database)');
  const attachmentRead=await read('modules/assets/server/src/adapters/attachment-read.ts');
  expect(attachmentRead).toContain('executeWithNativeEffects');
  expect(attachmentRead).toContain('maintenancePurchaseSourceReadLocks(database)');
  const files=await read('modules/files/server/src/adapters/attachments/service.ts');
  expect(files).toContain('executeWithNativeEffects(tx,await financeAttachmentSourceReadLocks');
  expect(files).toContain('executeWithNativeEffects(tx,await assetAttachmentSourceReadLocks');
  for(const path of [
   'modules/finance/server/src/adapters/refund-purchases.ts',
   'modules/finance/server/src/adapters/supplier-payment-corrections.ts',
  ]){
   const text=await read(path);
   expect(text).toContain('executeWithNativeEffects');
   expect(text).toContain('financeSourceDocumentReadLocks');
  }
  // Both withFinanceSourceDocuments sites route their descriptor-bearing
  // lists via executeWithNativeEffects at the same positions:
  // financeSourceDocumentReadLocks (spreads the maintenance finance
  // descriptor via financeSourceDocumentReadLeases) and fence() (includes
  // financeDocumentSourceGuards, which spreads
  // maintenanceFinanceSourceReadLocks(database) for assets.parts-costs).
  // Platform batch throws CROSS_DATABASE_TRANSACTION on descriptors, so
  // no transaction.batch may receive either list.
  const documents=await read('modules/finance/server/src/adapters/document-purchases.ts');
  expect(documents).toContain('maintenanceFinanceSourceReadLocks(database)');
  expect(documents).toContain('await executeWithNativeEffects(transaction,financeSourceDocumentReadLocks(transaction,actor.companyId),{db:transaction,companyId:actor.companyId})');
  expect(documents.split('await transaction.batch(financeSourceDocumentReadLocks(transaction,actor.companyId))').length-1).toBe(0);
  expect(documents).toContain('capability==="assets.parts-costs"?maintenanceFinanceSourceReadLocks(database):[]');
  expect(documents).toContain('await financeDocumentSourceGuards(transaction,actor,target.kind,target.id,target.capability');
  expect(documents.split('await executeWithNativeEffects(transaction,await fence(),{db:transaction,companyId:actor.companyId})').length-1).toBe(2);
  expect(documents.split('await transaction.batch(await fence())').length-1).toBe(0);
 });
});
