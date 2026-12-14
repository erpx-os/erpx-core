import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
const {controls,nextHeaders}=vi.hoisted(()=>({controls:vi.fn(),nextHeaders:{current:new Headers()}}));
vi.mock('server-only',()=>({}));
vi.mock('next/headers',()=>({headers:async()=>nextHeaders.current}));
vi.mock('@erpx/platform-runtime-server/public/runtime',()=>({holdingResources:async()=>({write:{}})}));
vi.mock('@erpx/learning-server/public/purchases',()=>({learningPurchaseControls:controls,requireLearningPurchasedRead:vi.fn()}));

import {
  createNativeLearningClient,
  nativeLearningAvailable,
  nativeLearningConfiguration,
  nativeLearningFailure,
  NativeLearningError,
} from '../../../modules/learning/server/src/public/native-learning';
import {readExecutiveMetricProjection, learningMetricHistoryAccess, completionsMetricBreakdown, overdueMetricBreakdown} from '../../../modules/learning/server/src/adapters/executive-metric-projections';
import {readFileSync} from 'node:fs';
import {createServer} from 'node:http';
import {resolve} from 'node:path';
import {nativeLearningCommandRoute} from '../../../products/learn/ui/src/lib/native-learning-command';
import {nativeLearningDetailPage,nativeLearningWorkspacePage} from '../../../platform/workplace/src/lib/native-learning';
import type {NativeLearningPageContext} from '../../../modules/learning/server/src/public/native-learning';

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
const actor:NativeLearningPageContext={
  userId:'reviewer',holdingId:'h001',holdingSlug:'acme',companyId:'company',
  branchId:null,departmentId:null,assignmentId:'assignment-reviewer',role:'owner',
  assignmentScope:'holding',scope:{kind:'holding'},authority:{revision:7,assignmentVersion:3},
  modules:['learning'],iam:{permissions:['records.read','records.write','records.review']},
};
const context={userId:'reviewer',holdingId:'h001',companyId:'company',branchId:null,
  departmentId:null,branchSlug:null,departmentSlug:null,assignmentId:'assignment-reviewer',
  assignmentVersion:3,revision:7,role:'owner',assignmentScopeKind:'holding',
  modules:['learning'],permissions:['records.read','records.write','records.review'],
  expiresAt:9_007_199_254_740_991};
const course={id:'course-1',company_id:'company',title:'Native course',
  description:'Native course description',provider:'Academy',duration_minutes:30,
  required_for:null,status:'published',created_by:'author',reviewed_by:'reviewer',
  reviewed_at:1_799_999_000_000,version:2,created_at:1_799_999_700_000,updated_at:1_799_999_900_000};
const assignment={id:'learning-assignment-1',company_id:'company',branch_id:'branch',
  department_id:'department',course_id:'course-1',course_version:2,learner_id:'learner',
  due_date:'2026-11-30',status:'in_progress',attendance:null,score_bps:null,
  result_evidence:null,completion_reason:null,created_by:'reviewer',version:2,
  created_at:1_799_999_700_000,updated_at:1_799_999_900_000,course_title:'Native course',
  required_for:'equipment_operator',learner_name:'Learner',learner_eligible:1 as const};
const person={id:'learner',name:'Learner',branch_id:'branch',department_id:'department'};
const event={id:'learning-assignment-event-1',assignment_id:'learning-assignment-1',version:1,
  action:'assign',actor_id:'reviewer',reason:'Required before operating equipment',
  status:'assigned',created_at:1_799_999_700_000};
const handoff={id:'learning-eligibility-1',assignment_id:'learning-assignment-1',
  company_id:'company',person_id:'person-learner',eligibility_code:'equipment_operator',
  source_assignment_version:2,status:'open',created_at:1_799_999_900_000};
const certificate={id:'learning-certificate-1',handoff_id:'learning-eligibility-1',
  company_id:'company',person_id:'person-learner',assignment_id:'learning-assignment-1',
  source_assignment_version:2,eligibility_code:'equipment_operator',valid_from:'2026-11-04',
  expires_on:'2028-11-04',completion_kind:'completed',
  evidence_ref:'Provider result and practical check',issued_by:'learner',
  created_at:1_799_999_900_000,revocation_id:null};
const eligibilityCertificate={id:'learning-certificate-1',handoff_id:'learning-eligibility-1',
  company_id:'company',branch_id:'branch',department_id:'department',person_id:'person-learner',
  assignment_id:'learning-assignment-1',source_assignment_version:3,
  eligibility_code:'equipment_operator',valid_from:'2026-11-04',expires_on:'2028-11-04',
  completion_kind:'completed',evidence_ref:'Provider result and practical check',issued_by:'learner',
  created_at:1_799_999_900_000,revocation_id:null,handoff_source_assignment_version:3,
  assignment_version:3,assignment_status:'completed',person_status:'active',
  person_merged_into_id:null,current:true,
  consumptions:[{id:'learning-benefit-1',election_id:'election-1',source_assignment_version:3,
    eligibility_code:'equipment_operator',source_digest:'a'.repeat(64),
    purpose:'Benefits eligibility at election creation',actor_id:'benefits-reviewer',
    command_id:'benefit-election-1',created_at:1_799_999_900_000}]};
const eligibilityFacts={person_id:'person-learner',eligibility_code:'equipment_operator',
  effective_date:'2026-11-04',eligible:true,certificates:[eligibilityCertificate]};
const input={holdingSlug:'acme',expected:{companyId:'company',assignmentId:'assignment-reviewer',revision:7,assignmentVersion:3}};
const ok=(value:unknown)=>new Response(JSON.stringify(value),{status:200,headers:{'content-type':'application/json'}});

beforeEach(()=>{controls.mockReset();controls.mockResolvedValue(undefined);});
afterEach(()=>{delete process.env.ERPX_NATIVE_LEARNING_CONFIG;vi.unstubAllEnvs();});

describe('native Learning transport',()=>{
 it('reads Executive metrics with the selected session and rejects a mismatched source page',async()=>{
  const query={metric:'overdue-required-learning',breakdown:'default'} as const;
  const data=[{label:'Training',value:'1'}];
  const source={label:'Training',page:1};
  const row={id:'assignment-1',facts:{id:'assignment-1',due_date:'2026-12-01',status:'assigned',
    version:1,created_at:0,updated_at:1},owner_id:'assignment-1',
    owner_kind:'learning_assignment',owner_args:null};
  const page={page:1,rows:[row],hasNext:false};
  const send=vi.fn()
    .mockResolvedValueOnce(ok({context,data}))
    .mockResolvedValueOnce(ok({context,data:{page:2,rows:[],hasNext:false}}))
    .mockResolvedValueOnce(ok({context,data:{available:true}}))
    .mockResolvedValueOnce(ok({context,data:page}))
    .mockResolvedValueOnce(ok({context,data:{...page,rows:[{...row,owner_id:'unrelated'}]}}))
    .mockResolvedValueOnce(ok({context,data:{...page,rows:[{...row,facts:{...row.facts,result_evidence:'private'}}]}}))
    .mockResolvedValueOnce(ok({context,data:{...page,hasNext:true}}))
    .mockResolvedValueOnce(ok({context,data:page}));
  const client=createNativeLearningClient(nativeLearningConfiguration(config()),send);
  await expect(client.executiveMetric(incoming(),actor,input,query)).resolves.toEqual(data);
  const [method,url,headers,body]=send.mock.calls[0]!;
  expect(method).toBe('POST');
  expect(url.pathname).toBe('/api/v1/holdings/acme/learning/executive-metric');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.has('idempotency-key')).toBe(false);
  expect(JSON.parse(body)).toEqual(query);
  await expect(client.executiveMetric(incoming(),actor,input,{...query,source:{label:'Training',page:1}}))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  await expect(client.executiveMetric(incoming(),actor,input,{...query,accessOnly:true}))
    .resolves.toEqual({available:true});
  await expect(client.executiveMetric(incoming(),actor,input,{...query,source}))
    .resolves.toEqual(page);
  await expect(client.executiveMetric(incoming(),actor,input,{...query,source}))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  await expect(client.executiveMetric(incoming(),actor,input,{...query,source}))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  await expect(client.executiveMetric(incoming(),actor,input,{...query,source}))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  await expect(client.executiveMetric(incoming(),actor,input,{...query,source:{...source,recordId:'unrelated'}}))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
 });

 it('reads safe-integer course durations and UTF-16 text boundaries',async()=>{
  const bounded={...course,title:'ก'.repeat(160),description:'ก'.repeat(3000),provider:'😀'.repeat(80),required_for:'😀'.repeat(60),duration_minutes:Number.MAX_SAFE_INTEGER};
  const response=(item:unknown)=>ok({data:{courses:[item],assignments:[],people:[],canWrite:true,canReview:true,actorId:'reviewer'},context});
  const accepted=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(response(bounded)));
  expect((await accepted.workspace(incoming(),actor,input)).courses).toEqual([bounded]);
  for(const invalid of [
   {...bounded,duration_minutes:Number.MAX_SAFE_INTEGER+1},
   {...bounded,duration_minutes:0},
   {...bounded,title:`${'😀'.repeat(80)}ก`},
   {...bounded,provider:`${'😀'.repeat(80)}ก`},
   {...bounded,title:'bad\u0000title'},
  ]){
   const rejected=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(response(invalid)));
   await expect(rejected.workspace(incoming(),actor,input)).rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  }
  const control={...course,title:'\u0085Learn\nSafety',description:'First\nsecond',provider:'Team'};
  const retained=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(response(control)));
  expect((await retained.workspace(incoming(),actor,input)).courses).toEqual([control]);
 });
 it('forwards the exact workspace Host, session, personal selector and context CAS',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:{courses:[course],assignments:[{...assignment,learner_id:'reviewer'}],people:[person],canWrite:true,canReview:true,actorId:'reviewer'},context}));
  const learning=createNativeLearningClient(nativeLearningConfiguration(config()),transport);
  const result=await learning.workspace(incoming(),actor,{...input,personal:true});
  expect(result.courses).toEqual([course]);
  expect(result.assignments).toEqual([{...assignment,learner_id:'reviewer'}]);
  expect(result.people).toEqual([person]);
  const [method,url,headers,body]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/learning/workspace?personal=true');
  expect(headers.get('host')).toBe('acme.example.com');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('x-erpx-context-assignment')).toBe('assignment-reviewer');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(headers.get('idempotency-key')).toBeNull();
  expect(body).toBeUndefined();
 });

 it('forwards the exact scoped detail path and complete detail evidence',async()=>{
  const branchActor={...actor,branchId:'branch',departmentId:'department',scope:{kind:'department' as const,branchSlug:'north',departmentSlug:'team'}};
  const branchContext={...context,branchId:'branch',departmentId:'department',branchSlug:'north',departmentSlug:'team'};
  const transport=vi.fn().mockResolvedValue(ok({data:{courses:[course],assignments:[{...assignment,version:2}],people:[person],canWrite:true,canReview:true,actorId:'reviewer',assignment,history:[event],handoff,certificate,benefitContinuation:null},context:branchContext}));
  const learning=createNativeLearningClient(nativeLearningConfiguration(config()),transport);
  const result=await learning.detail(incoming(),branchActor,'learning-assignment-1',{...input,branchSlug:'north',departmentSlug:'team'});
  expect(result.assignment.status).toBe('in_progress');
  expect(result.certificate?.id).toBe('learning-certificate-1');
  const [method,url,headers]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/learning/assignments/learning-assignment-1');
  expect(headers.get('x-erpx-workspace-branch')).toBe('north');
  expect(headers.get('x-erpx-workspace-department')).toBe('team');
 });

 it('accepts the exact Rust benefitContinuation detail field and rejects drift',async()=>{
  const base={courses:[course],assignments:[assignment],people:[person],canWrite:true,canReview:true,actorId:'reviewer',assignment,history:[event],handoff,certificate};
  const detail=async(value:unknown)=>{
   const learning=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(ok({data:{...base,benefitContinuation:value},context})));
   return learning.detail(incoming(),actor,'learning-assignment-1',input);
  };
  expect((await detail(null)).benefitContinuation).toBeNull();
  expect((await detail({eligibilityCode:'equipment_operator'})).benefitContinuation).toEqual({eligibilityCode:'equipment_operator'});
  for(const invalid of [
   {eligibilityCode:'equipment_operator',href:'/holdings/acme/learning'},
   {eligibilityCode:''},
   {eligibilityCode:'a\nb'},
   {eligibilityCode:'x'.repeat(121)},
   {code:'equipment_operator'},
   'equipment_operator',
  ]){
   await expect(detail(invalid)).rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  }
  // A missing field is a parity break too: the native handler always emits it.
  const learning=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(ok({data:base,context})));
  await expect(learning.detail(incoming(),actor,'learning-assignment-1',input)).rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
 });

 it('reads Unicode assignment, person, event and evidence within UTF-16 limits',async()=>{
  const saved={...assignment,course_title:'ก'.repeat(160),learner_name:'😀'.repeat(150),result_evidence:'ก'.repeat(3000),completion_reason:'😀'.repeat(1500)};
  const member={...person,name:'😀'.repeat(150)};
  const history={...event,reason:'😀'.repeat(1500)};
  const payload=(assignmentValue:unknown,historyValue:unknown,personValue:unknown)=>({data:{courses:[course],assignments:[assignmentValue],people:[personValue],canWrite:true,canReview:true,actorId:'reviewer',assignment:assignmentValue,history:[historyValue],handoff:null,certificate:null,benefitContinuation:null},context});
  const accepted=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(ok(payload(saved,history,member))));
  const detail=await accepted.detail(incoming(),actor,'learning-assignment-1',input);
  expect(detail.assignment.result_evidence).toBe(saved.result_evidence);
  expect(detail.history[0].reason).toBe(history.reason);
  for(const data of [
   payload({...saved,result_evidence:`${'😀'.repeat(1500)}ก`},history,member),
   payload(saved,{...history,reason:`${'😀'.repeat(1500)}ก`},member),
   payload(saved,history,{...member,name:`${'😀'.repeat(150)}ก`}),
  ]){
   const rejected=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(ok(data)));
   await expect(rejected.detail(incoming(),actor,'learning-assignment-1',input)).rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  }
 });

 it('preserves exact Unicode and embedded controls in eligibility handoff transport',async()=>{
  for(const code of ['ช'.repeat(120),'😀'.repeat(60),'a\nb\u0085c']){
   const evidence={...eligibilityCertificate,eligibility_code:code,consumptions:[]};
   const facts={...eligibilityFacts,eligibility_code:code,certificates:[evidence]};
   const transport=vi.fn().mockResolvedValue(ok({data:facts,context}));
   const client=createNativeLearningClient(nativeLearningConfiguration(config()),transport);
   expect((await client.eligibilityFacts(incoming(),actor,'person-learner',code,'2026-11-04',input)).eligibility_code).toBe(code);
  }
  const transport=vi.fn();
  const client=createNativeLearningClient(nativeLearningConfiguration(config()),transport);
  for(const code of [' ab','ab ','\ufeffab','ab\ufeff']){
   await expect(client.eligibilityFacts(incoming(),actor,'person-learner',code,'2026-11-04',input)).rejects.toMatchObject({code:'NATIVE_LEARNING_REQUEST_INVALID'});
  }
  expect(transport).not.toHaveBeenCalled();
 });

 it('reads bounded eligibility handoff facts for one person and effective date',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:eligibilityFacts,context}));
  const learning=createNativeLearningClient(nativeLearningConfiguration(config()),transport);
  const result=await learning.eligibilityFacts(incoming(),actor,'person-learner','equipment_operator','2026-11-04',input);
  expect(result.eligible).toBe(true);
  expect(result.certificates[0].current).toBe(true);
  expect(result.certificates[0].consumptions[0].election_id).toBe('election-1');
  const [method,url,headers]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/learning/eligibility/person-learner?code=equipment_operator&effectiveDate=2026-11-04');
  expect(headers.get('host')).toBe('acme.example.com');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('idempotency-key')).toBeNull();
 });

 it('rejects invalid eligibility facts responses and request dates',async()=>{
  const learning=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{...eligibilityFacts,certificates:[{...eligibilityCertificate,company_id:'foreign'}]},context}),
  ));
  await expect(learning.eligibilityFacts(incoming(),actor,'person-learner','equipment_operator','2026-11-04',input))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  const inconsistent=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{...eligibilityFacts,eligible:false},context}),
  ));
  await expect(inconsistent.eligibilityFacts(incoming(),actor,'person-learner','equipment_operator','2026-11-04',input))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  const extra=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{...eligibilityFacts,extra:true},context}),
  ));
  await expect(extra.eligibilityFacts(incoming(),actor,'person-learner','equipment_operator','2026-11-04',input))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  await expect(inconsistent.eligibilityFacts(incoming(),actor,'person-learner','equipment_operator','2026-02-30',input))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_REQUEST_INVALID'});
  await expect(inconsistent.eligibilityFacts(incoming(),actor,'person-learner',' equipment_operator','2026-11-04',input))
    .rejects.toMatchObject({code:'NATIVE_LEARNING_REQUEST_INVALID'});
  const missing=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(
    new Response(JSON.stringify({error:{code:'LEARNING_ELIGIBILITY_NOT_FOUND',message:'Not found.'}}),{status:404,headers:{'content-type':'application/json'}}),
  ));
  await expect(missing.eligibilityFacts(incoming(),actor,'person-learner','equipment_operator','2026-11-04',input))
    .rejects.toMatchObject({code:'LEARNING_ELIGIBILITY_NOT_FOUND',status:404});
 });

 it('accepts fused purchase controls on workspace and detail reads and rejects malformed purchases',async()=>{
  const purchases={'learn.courses':{newWork:true,settleExisting:true,history:false,revision:'rev-1'},'learn.assignments':{newWork:true,settleExisting:true,history:true,revision:'rev-1'},'learn.results':{newWork:false,settleExisting:true,history:false,revision:'rev-1'},'learn.certificates':{newWork:false,settleExisting:false,history:false,revision:'rev-1'},'people.learner-reference':{newWork:true,settleExisting:true,history:false,revision:'rev-1'}};
  const workspaceData={courses:[course],assignments:[assignment],people:[person],canWrite:true,canReview:true,actorId:'reviewer',purchases};
  const via=(data:unknown)=>createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(ok({data,context})));
  expect((await via(workspaceData).workspace(incoming(),actor,input)).purchases).toEqual(purchases);
  expect((await via({...workspaceData,purchases:{'learn.courses':purchases['learn.courses']}}).workspace(incoming(),actor,input)).purchases).toEqual({'learn.courses':purchases['learn.courses']});
  const detailData={courses:[course],assignments:[assignment],people:[person],canWrite:true,canReview:true,actorId:'reviewer',assignment,history:[event],handoff,certificate,benefitContinuation:null,purchases};
  expect((await via(detailData).detail(incoming(),actor,'learning-assignment-1',input)).purchases).toEqual(purchases);
  for(const invalid of [
   {...workspaceData,purchases:null},
   {...workspaceData,purchases:{'learn.unknown':purchases['learn.courses']}},
   {...workspaceData,purchases:{'learn.courses':{newWork:true,settleExisting:true,history:true}}},
   {...workspaceData,purchases:{'learn.courses':{newWork:true,settleExisting:true,history:'yes',revision:'rev-1'}}},
   {...workspaceData,purchases:{'learn.courses':{...purchases['learn.courses'],extra:true}}},
   {...workspaceData,purchases:{'learn.courses':{...purchases['learn.courses'],revision:7}}},
  ]){
   await expect(via(invalid).workspace(incoming(),actor,input)).rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  }
  await expect(via({...detailData,purchases:null}).detail(incoming(),actor,'learning-assignment-1',input)).rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
 });

 it('passes fused native page reads through without a TypeScript purchase preflight',async()=>{
  const purchases={'learn.courses':{newWork:true,settleExisting:true,history:false,revision:'rev-1'},'learn.assignments':{newWork:true,settleExisting:true,history:true,revision:'rev-1'},'learn.results':{newWork:false,settleExisting:true,history:false,revision:'rev-1'},'learn.certificates':{newWork:false,settleExisting:false,history:false,revision:'rev-1'},'people.learner-reference':{newWork:true,settleExisting:true,history:false,revision:'rev-1'}};
  const redacted={...assignment,status:'completed',attendance:null,score_bps:null,result_evidence:null,completion_reason:null,version:3};
  const server=createServer((req,res)=>{
   const reply=(status:number,body:unknown)=>{res.writeHead(status,{'content-type':'application/json'});res.end(JSON.stringify(body));};
   if(req.url?.includes('/learning/assignments/')){reply(403,{error:{code:'PACKAGE_REQUIRED',message:'This Learning work requires its purchased capability or retained history.'}});return;}
   reply(200,{data:{courses:[],assignments:[redacted],people:[],canWrite:true,canReview:true,actorId:'reviewer',purchases},context});
  });
  await new Promise<void>((resolve)=>server.listen(44993,'127.0.0.1',resolve));
  try{
   process.env.ERPX_NATIVE_LEARNING_CONFIG=config();
   nextHeaders.current=incoming();
   controls.mockReset();
   const page=await nativeLearningWorkspacePage(actor as never,false);
   expect(page.purchases).toEqual(purchases);
   expect(page.assignments[0].attendance).toBeNull();
   expect(controls).not.toHaveBeenCalled();
   await expect(nativeLearningDetailPage(actor as never,'learning-assignment-1')).rejects.toMatchObject({status:403,code:'PACKAGE_REQUIRED'});
   expect(controls).not.toHaveBeenCalled();
  }finally{
   await new Promise<void>((resolve)=>server.close(()=>resolve()));
  }
 });

 it('forwards exact course, assignment and certificate command bodies with keys',async()=>{
  const transport=vi.fn()
    .mockResolvedValueOnce(ok({data:{id:'learning-course-key-1',status:'draft',version:1},context}))
    .mockResolvedValueOnce(ok({data:{id:'course-1',status:'published',version:2},context}))
    .mockResolvedValueOnce(ok({data:{id:'learning-assignment-key-1',status:'assigned',version:1},context}))
    .mockResolvedValueOnce(ok({data:{id:'learning-assignment-1',status:'completed',version:3},context}))
    .mockResolvedValueOnce(ok({data:{id:'learning-certificate-1',status:'revoked',version:2},context}));
  const learning=createNativeLearningClient(nativeLearningConfiguration(config()),transport);
  const createCourse={title:'Native course',description:'Native course description',provider:'Academy',durationMinutes:30,requiredFor:'equipment_operator'};
  expect(await learning.createCourse(incoming(),actor,JSON.stringify(createCourse),'learning-course-command-1',input))
    .toEqual({id:'learning-course-key-1',status:'draft',version:1});
  expect(await learning.changeCourse(incoming(),actor,'course-1',JSON.stringify({action:'publish',expectedVersion:1,reason:'Independent review completed'}),'learning-course-command-2',input))
    .toEqual({id:'course-1',status:'published',version:2});
  const createAssignment={courseId:'course-1',courseVersion:2,learnerId:'learner',dueDate:'2026-11-30',reason:'Required before operating equipment'};
  expect(await learning.createAssignment(incoming(),actor,JSON.stringify(createAssignment),'learning-assignment-command-1',input))
    .toEqual({id:'learning-assignment-key-1',status:'assigned',version:1});
  const complete={action:'complete',expectedVersion:2,reason:'Course and assessment completed',attendance:'attended',scoreBps:9500,evidence:'Provider result and practical check',certificateValidFrom:'2026-11-04',certificateExpiresOn:'2028-11-04',attachmentSetIds:[]};
  expect(await learning.changeAssignment(incoming(),actor,'learning-assignment-1',JSON.stringify(complete),'learning-assignment-command-2',input))
    .toEqual({id:'learning-assignment-1',status:'completed',version:3});
  expect(await learning.revokeCertificate(incoming(),actor,'learning-certificate-1',JSON.stringify({expectedAssignmentVersion:2,reason:'Independent owner retires this certificate'}),'learning-certificate-command-1',input))
    .toEqual({id:'learning-certificate-1',status:'revoked',version:2});
  const calls=transport.mock.calls;
  expect(calls[0][1].toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/learning/courses');
  expect(JSON.parse(calls[0][3]!)).toEqual(createCourse);
  expect(calls[1][1].toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/learning/courses/course-1');
  expect(calls[2][1].toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/learning/assignments');
  expect(calls[3][1].toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/learning/assignments/learning-assignment-1');
  expect(JSON.parse(calls[3][3]!)).toEqual(complete);
  expect(calls[4][1].toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/learning/certificates/learning-certificate-1/revoke');
  expect(calls.every(call=>call[2].get('content-type')==='application/json')).toBe(true);
  expect(calls.map(call=>call[2].get('idempotency-key'))).toEqual([
    'learning-course-command-1','learning-course-command-2','learning-assignment-command-1',
    'learning-assignment-command-2','learning-certificate-command-1',
  ]);
 });

 it('surfaces a bounded owner error with its status, code and message',async()=>{
  const transport=vi.fn().mockResolvedValue(new Response(
    JSON.stringify({error:{code:'LEARNING_STATE_CHANGED',message:'Reload the current assignment.'}}),
    {status:409,headers:{'content-type':'application/json'}},
  ));
  const learning=createNativeLearningClient(nativeLearningConfiguration(config()),transport);
  await expect(learning.changeAssignment(incoming(),actor,'learning-assignment-1',JSON.stringify({action:'start',expectedVersion:1,reason:'Learner starts the course'}),'learning-assignment-command-3',input))
    .rejects.toMatchObject({code:'LEARNING_STATE_CHANGED',status:409,message:'Reload the current assignment.'});
 });

 it('rejects foreign scope, duplicate rows, extra keys and changed context',async()=>{
  const foreign=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{courses:[{...course,company_id:'foreign'}],assignments:[],people:[],canWrite:false,canReview:false,actorId:'reviewer'},context}),
  ));
  await expect(foreign.workspace(incoming(),actor,input)).rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  const duplicate=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{courses:[course],assignments:[assignment,assignment],people:[],canWrite:false,canReview:false,actorId:'reviewer'},context}),
  ));
  await expect(duplicate.workspace(incoming(),actor,input)).rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  const extra=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{courses:[course],assignments:[],people:[],canWrite:false,canReview:false,actorId:'reviewer',extra:'field'},context}),
  ));
  await expect(extra.workspace(incoming(),actor,input)).rejects.toMatchObject({code:'NATIVE_LEARNING_RESPONSE_INVALID'});
  const changed=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{courses:[],assignments:[],people:[],canWrite:false,canReview:false,actorId:'reviewer'},context:{...context,revision:8}}),
  ));
  await expect(changed.workspace(incoming(),actor,input)).rejects.toMatchObject({code:'NATIVE_LEARNING_CONTEXT_CHANGED'});
  const unknownHost=createNativeLearningClient(nativeLearningConfiguration(config()),vi.fn());
  await expect(unknownHost.workspace(incoming({host:'evil.example.com'}),actor,input)).rejects.toMatchObject({code:'NATIVE_LEARNING_AUTHORITY_INVALID'});
 });

 it('fails closed when native Learning configuration is absent and retains attached completion only when unconfigured',async()=>{
  delete process.env.ERPX_NATIVE_LEARNING_CONFIG;
  expect(nativeLearningAvailable()).toBe(false);
  expect(await nativeLearningCommandRoute(actor as never,{entity:'course',title:'Native course'},'learning-course-command-9',incoming())).toBeUndefined();
  process.env.ERPX_NATIVE_LEARNING_CONFIG=config();
  await expect(nativeLearningCommandRoute(actor as never,{entity:'assignment',id:'learning-assignment-1',action:'complete',attachmentSetIds:['set-1']},'learning-assignment-command-9',incoming()))
    .rejects.toMatchObject({status:422,code:'LEARNING_ATTACHMENTS_UNAVAILABLE'});
 });

 it('rejects a configured native page read instead of falling back when configuration is absent',async()=>{
  delete process.env.ERPX_NATIVE_LEARNING_CONFIG;
  await expect(nativeLearningWorkspacePage(actor as never,false))
    .rejects.toMatchObject({status:503,code:'NATIVE_LEARNING_UNAVAILABLE'});
  await expect(nativeLearningDetailPage(actor as never,'learning-assignment-1'))
    .rejects.toMatchObject({status:503,code:'NATIVE_LEARNING_UNAVAILABLE'});
  process.env.ERPX_NATIVE_LEARNING_CONFIG='{not-json';
  await expect(nativeLearningWorkspacePage(actor as never,false))
    .rejects.toMatchObject({status:503,code:'NATIVE_LEARNING_UNAVAILABLE'});
 });

 it('enforces the retained package preflight before a configured native command',async()=>{
  process.env.ERPX_NATIVE_LEARNING_CONFIG=config();
  controls.mockResolvedValue({'learn.courses':{newWork:false,settleExisting:false,history:true,revision:'1'}});
  await expect(nativeLearningCommandRoute(actor as never,{entity:'course',title:'Native course',description:'Native course description',provider:'Academy',durationMinutes:30},'learning-course-command-10',incoming()))
    .rejects.toMatchObject({status:403,code:'LEARNING_PURCHASE_REQUIRED'});
 });

 it('maps a malformed configured native selector to a bounded 503 without fallback',async()=>{
  process.env.ERPX_NATIVE_LEARNING_CONFIG='{not-json';
  await expect(nativeLearningCommandRoute(actor as never,{entity:'course'},'learning-course-command-11',incoming()))
    .rejects.toMatchObject({status:503,code:'NATIVE_LEARNING_UNAVAILABLE'});
 });

 it('rejects reserved loopback ports, insecure Holding origins and malformed configuration',()=>{
  expect(()=>createNativeLearningClient(nativeLearningConfiguration(config({privateBaseUrl:'http://127.0.0.1:3100'})),vi.fn())).toThrow();
  expect(()=>createNativeLearningClient(nativeLearningConfiguration(config({privateBaseUrl:'http://10.0.0.1:44993'})),vi.fn())).toThrow();
  expect(()=>createNativeLearningClient(nativeLearningConfiguration(config({
    holdings:[{origin:'http://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  })),vi.fn())).toThrow();
  expect(()=>nativeLearningConfiguration('{not-json')).toThrow();
 });

 it('reads Learning executive aggregates, source pages and history access from the native route',async()=>{
  expect(completionsMetricBreakdown('default')).toBe('month');
  expect(completionsMetricBreakdown('status')).toBe('month');
  expect(completionsMetricBreakdown('branch')).toBe('branch');
  expect(overdueMetricBreakdown('month')).toBe('default');
  expect(overdueMetricBreakdown('status')).toBe('status');
  const row={id:'assignment-1',facts:{id:'assignment-1',due_date:'2026-12-01',status:'assigned',version:1,created_at:0,updated_at:1},owner_id:'assignment-1',owner_kind:'learning_assignment',owner_args:null};
  type Body={metric?:string,accessOnly?:boolean,source?:{page:number}}&Record<string,unknown>;
  const requests:{body:Body,revision:string}[]=[];
  const server=createServer((req,res)=>{
   let text='';req.setEncoding('utf8');
   req.on('data',(chunk:string)=>{text+=chunk;});
   req.on('end',()=>{
    const body=JSON.parse(text) as Body;
    requests.push({body,revision:req.headers['x-erpx-context-revision'] as string});
    const reply=(status:number,data:unknown)=>{res.writeHead(status,{'content-type':'application/json'});res.end(JSON.stringify({data,context}));};
    if(body.accessOnly&&body.metric==='learning-completions'){res.writeHead(403,{'content-type':'application/json'});res.end(JSON.stringify({error:{code:'METRIC_SOURCE_UNAVAILABLE',message:'This Learning metric requires its purchased history and current source authority.'}}));return;}
    if(body.accessOnly){reply(200,{available:true});return;}
    if(body.source){reply(200,{rows:[row],page:body.source.page,hasNext:false});return;}
    if(body.metric==='learning-completions'){reply(200,[{label:'2026-01',value:'2'}]);return;}
    reply(200,[{label:'Training',value:'1'}]);
   });
  });
  await new Promise<void>((resolve)=>server.listen(44993,'127.0.0.1',resolve));
  try{
   process.env.ERPX_NATIVE_LEARNING_CONFIG=config();
   nextHeaders.current=incoming();
   const filters={from:'2026-01-01',to:'2026-01-31',currency:'THB'};
   const completions=await readExecutiveMetricProjection({} as never,actor as never,'learning-completions',filters,'default');
   expect(completions.raw).toEqual([{label:'2026-01',value:'2'}]);
   expect(requests[0].body).toEqual({metric:'learning-completions',breakdown:'month',from:Date.parse('2026-01-01'),toExclusive:Date.parse('2026-01-31')+86400000});
   expect(requests[0].revision).toBe('7');
   const source=await completions.source({label:'2026-01',page:1},'2');
   expect(source.row).toEqual({name:'2026-01',reported_total:'2',description:'Completion event time (UTC) · 2026-01-01 to 2026-01-31 · THB'});
   expect(source.rows).toEqual([row]);expect(source.page).toBe(1);expect(source.hasNext).toBe(false);
   expect(requests[1].body).toEqual({metric:'learning-completions',breakdown:'month',from:Date.parse('2026-01-01'),toExclusive:Date.parse('2026-01-31')+86400000,source:{label:'2026-01',page:1}});
   const overdue=await readExecutiveMetricProjection({} as never,actor as never,'overdue-required-learning',filters,'status');
   expect(overdue.raw).toEqual([{label:'Training',value:'1'}]);
   expect(requests[2].body).toEqual({metric:'overdue-required-learning',breakdown:'status'});
   await expect(readExecutiveMetricProjection({} as never,actor as never,'headcount',filters,'default')).rejects.toMatchObject({status:422,code:'METRIC_UNSUPPORTED'});
   await expect(learningMetricHistoryAccess(actor as never)).resolves.toEqual({'learning-completions':false,'overdue-required-learning':true});
   const access=requests.slice(3);
   expect(access).toHaveLength(2);
   expect(access.map((entry)=>entry.body)).toEqual(expect.arrayContaining([
    {metric:'learning-completions',breakdown:'default',from:0,toExclusive:1,accessOnly:true},
    {metric:'overdue-required-learning',breakdown:'default',accessOnly:true},
   ]));
   delete process.env.ERPX_NATIVE_LEARNING_CONFIG;
   const before=requests.length;
   await expect(readExecutiveMetricProjection({} as never,actor as never,'overdue-required-learning',filters,'default')).rejects.toMatchObject({status:503,code:'NATIVE_LEARNING_UNAVAILABLE'});
   expect(requests).toHaveLength(before);
  }finally{
   await new Promise<void>((resolve)=>server.close(()=>resolve()));
  }
 });

 it('retires the TypeScript executive-metric builders in favour of the native owner',()=>{
  expect(()=>readFileSync(resolve(__dirname,'../../../modules/learning/server/src/adapters/executive-metric-http.ts'),'utf8')).toThrow();
  const barrel=readFileSync(resolve(__dirname,'../../../modules/learning/server/src/public/executive-metric-projections.ts'),'utf8');
  for(const name of ['learningExecutiveMetricQuery','learningExecutiveMetricAccessQuery','learningExecutiveMetricSourceQuery','readNativeLearningExecutiveMetric','readNativeLearningMetricAccess','learningMetricHistoryAccessFromNative','LearningExecutiveMetricId','LearningExecutiveMetricCaller']) expect(barrel).not.toContain(name);
  const rust=readFileSync(resolve(__dirname,'../../../modules/learning/server/src/adapters/native_lane_31/domain.rs'),'utf8');
  expect(rust).toContain('"learning-completions" | "completion" => Some(Self::Completion)');
  expect(rust).toContain('"overdue-required-learning" | "overdue" => Some(Self::Overdue)');
 });

 it('maps transport failures to the retained page/route status policy',()=>{
  expect(nativeLearningFailure(new NativeLearningError('NATIVE_LEARNING_CONTEXT_CHANGED')))
    .toMatchObject({status:409,code:'WORK_CONTEXT_CHANGED'});
  expect(nativeLearningFailure(new NativeLearningError('NATIVE_LEARNING_REQUEST_INVALID')))
    .toMatchObject({status:422,code:'LEARNING_REQUEST_INVALID'});
  expect(nativeLearningFailure(new NativeLearningError('NATIVE_LEARNING_AUTHORITY_INVALID')))
    .toMatchObject({status:503,code:'NATIVE_LEARNING_UNAVAILABLE'});
  expect(nativeLearningFailure(new NativeLearningError('NATIVE_LEARNING_CONFIGURATION_INVALID')))
    .toMatchObject({status:503,code:'NATIVE_LEARNING_UNAVAILABLE'});
  expect(nativeLearningFailure(new NativeLearningError('LEARNING_STATE_CHANGED',409,'Reload.')))
    .toMatchObject({status:409,code:'LEARNING_STATE_CHANGED'});
  expect(nativeLearningFailure(new Error('other'))).toBeUndefined();
 });
});
