import {describe,it,expect,vi,afterEach} from 'vitest';
vi.mock('server-only',()=>({}));
const readerHeadersState=vi.hoisted(()=>({value:new Headers(),fail:false}));
vi.mock('@erpx/identity-access-server/public/authorization',()=>({currentSession:async()=>{if(readerHeadersState.fail)throw new Error("outside request scope");return {requestHeaders:readerHeadersState.value};}}));
import {nativeProjectGraph} from '../../../modules/projects/server/src/adapters/native-project-graph';
import {
  createNativeProjectsClient,
  nativeProjectsAvailable,
  nativeProjectsConfiguration,
  NativeProjectsError,
  type NativeProjectsPageContext,
} from '../../../modules/projects/ui/src/public/native-project-wbs';
import { nativeProjectsFailure } from '../../../modules/projects/ui/src/public/native-project-wbs-page';
import { createNativeProjectAttachmentClient } from '../../../modules/projects/ui/src/public/native-project-attachment';
import { createNativeProjectStructureClient, nativeProjectStructureCommand } from '../../../modules/projects/ui/src/public/native-project-structure';

const config=(overrides:Record<string,unknown>={})=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44992',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  ...overrides,
});
const incoming=(overrides:Record<string,string>={})=>new Headers({
  host:'acme.example.com',
  cookie:'__Host-erpx-product=session',
  ...overrides,
});
const actor:NativeProjectsPageContext={
  userId:'user',holdingId:'h001',holdingSlug:'acme',companyId:'company',
  branchId:null,departmentId:null,assignmentId:'assignment',role:'owner',
  assignmentScope:'holding',scope:{kind:'holding'},authority:{revision:7,assignmentVersion:3},
  modules:['projects'],iam:{permissions:['records.read']},
};
const context={userId:'user',holdingId:'h001',companyId:'company',branchId:null,
  departmentId:null,branchSlug:null,departmentSlug:null,assignmentId:'assignment',
  assignmentVersion:3,revision:7,role:'owner',assignmentScopeKind:'holding',
  modules:['projects'],permissions:['records.read'],
  expiresAt:9_007_199_254_740_991};
const project={id:'project',company_id:'company',branch_id:'branch',department_id:'department',
  title:'Reviewed project',description:'Bounded project read fixture',owner_user_id:'owner',
  lifecycle_status:'active',version:4,updated_at:10};
const milestone={id:'m-child',company_id:'company',project_id:'project',parent_milestone_id:null,
  ordinal_position:0,title:'Delivery package',description:'',due_at:1000,owner_user_id:'owner',
  owner_name:null,state:'planned',is_overdue:true,version:1,created_by:'owner',completed_at:null,
  created_at:10,updated_at:10,depends_on_ids:[],depends_on_titles:[],blocked_by_titles:[],blocked_by_count:0};
const input={holdingSlug:'acme',expected:{companyId:'company',assignmentId:'assignment',revision:7,assignmentVersion:3}};
const ok=(value:unknown)=>new Response(JSON.stringify(value),{status:200,headers:{'content-type':'application/json'}});

describe('native Projects WBS transport',()=>{
 it('forwards the configured Holding, session, CAS and workspace to the WBS read',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:{project,milestones:[milestone]},context}));
  const client=createNativeProjectsClient(nativeProjectsConfiguration(config()),transport);
  const result=await client.wbs(incoming(),actor,'project',input);
  expect(result).toEqual({project,milestones:[milestone]});
  const [method,url,headers,body]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/projects/project/wbs');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('x-erpx-context-assignment')).toBe('assignment');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(headers.get('idempotency-key')).toBeNull();
  expect(body).toBeUndefined();
 });

 it('forwards the selected branch workspace slug as context CAS input',async()=>{
  const branchActor={...actor,branchId:'branch',scope:{kind:'branch' as const,branchSlug:'north'}};
  const branchContext={...context,branchId:'branch',branchSlug:'north'};
  const transport=vi.fn().mockResolvedValue(ok({data:{project,milestones:[milestone]},context:branchContext}));
  const client=createNativeProjectsClient(nativeProjectsConfiguration(config()),transport);
  await client.wbs(incoming(),branchActor,'project',{...input,branchSlug:'north'});
  const [,url,headers]=transport.mock.calls[0];
  expect(url.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/projects/project/wbs');
  expect(headers.get('x-erpx-workspace-branch')).toBe('north');
 });

 it('surfaces a bounded owner error with its status, code and message',async()=>{
  const transport=vi.fn().mockResolvedValue(new Response(
    JSON.stringify({error:{code:'PROJECT_PACKAGE_PARENT_INVALID',message:'Reload the current project structure.'}}),
    {status:409,headers:{'content-type':'application/json'}},
  ));
  const client=createNativeProjectsClient(nativeProjectsConfiguration(config()),transport);
  await expect(client.wbs(incoming(),actor,'project',input)).rejects.toMatchObject({
    code:'PROJECT_PACKAGE_PARENT_INVALID',status:409,
    message:'Reload the current project structure.',
  });
 });

 it('accepts distinct dependency IDs with repeated display titles',async()=>{
  const successor={...milestone,id:'successor',title:'Successor',depends_on_ids:['a','b'],
    depends_on_titles:['Delivery','Delivery'],blocked_by_titles:['Delivery','Delivery'],blocked_by_count:2};
  const transport=vi.fn().mockResolvedValue(ok({data:{project,milestones:[
    {...milestone,id:'a',title:'Delivery'},{...milestone,id:'b',title:'Delivery'},successor,
  ]},context}));
  const client=createNativeProjectsClient(nativeProjectsConfiguration(config()),transport);
  const result=await client.wbs(incoming(),actor,'project',input);
  expect(result.milestones).toHaveLength(3);
  expect(result.milestones[2].blocked_by_count).toBe(2);
 });

 it('rejects an unconfigured host, changed context and malformed responses before returning data',async()=>{
  const client=createNativeProjectsClient(nativeProjectsConfiguration(config()),vi.fn());
  await expect(client.wbs(incoming({host:'evil.example.com'}),actor,'project',input))
    .rejects.toMatchObject({code:'NATIVE_PROJECTS_AUTHORITY_INVALID'});
  const changed=createNativeProjectsClient(nativeProjectsConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{project,milestones:[milestone]},context:{...context,revision:8}}),
  ));
  await expect(changed.wbs(incoming(),actor,'project',input))
    .rejects.toMatchObject({code:'NATIVE_PROJECTS_CONTEXT_CHANGED'});
  const malformed=createNativeProjectsClient(nativeProjectsConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{project:{...project,extra:'field'},milestones:[milestone]},context}),
  ));
  await expect(malformed.wbs(incoming(),actor,'project',input))
    .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});
  const duplicate=createNativeProjectsClient(nativeProjectsConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{project,milestones:[milestone,milestone]},context}),
  ));
  await expect(duplicate.wbs(incoming(),actor,'project',input))
    .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});
  const missingParent=createNativeProjectsClient(nativeProjectsConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{project,milestones:[{...milestone,parent_milestone_id:'missing'}]},context}),
  ));
  await expect(missingParent.wbs(incoming(),actor,'project',input))
    .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});
  const missingDependency=createNativeProjectsClient(nativeProjectsConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{project,milestones:[{...milestone,depends_on_ids:['missing'],depends_on_titles:['Missing']}]},context}),
  ));
  await expect(missingDependency.wbs(incoming(),actor,'project',input))
    .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});
  const invalidCompletion=createNativeProjectsClient(nativeProjectsConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{project,milestones:[{...milestone,state:'completed'}]},context}),
  ));
  await expect(invalidCompletion.wbs(incoming(),actor,'project',input))
    .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});
  const foreignProject=createNativeProjectsClient(nativeProjectsConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{project:{...project,company_id:'foreign'},milestones:[milestone]},context}),
  ));
  await expect(foreignProject.wbs(incoming(),actor,'project',input))
    .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});
 });

 it('fails closed when the native Projects configuration is absent',()=>{
  const previous=process.env.ERPX_NATIVE_PROJECTS_CONFIG;
  delete process.env.ERPX_NATIVE_PROJECTS_CONFIG;
  expect(nativeProjectsAvailable()).toBe(false);
  if(previous!==undefined)process.env.ERPX_NATIVE_PROJECTS_CONFIG=previous;
 });

 it('rejects reserved loopback ports, insecure Holding origins and malformed configuration',()=>{
  expect(()=>createNativeProjectsClient(nativeProjectsConfiguration(config({privateBaseUrl:'http://127.0.0.1:3100'})),vi.fn())).toThrow();
  expect(()=>createNativeProjectsClient(nativeProjectsConfiguration(config({privateBaseUrl:'http://10.0.0.1:44992'})),vi.fn())).toThrow();
  expect(()=>createNativeProjectsClient(nativeProjectsConfiguration(config({
    holdings:[{origin:'http://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  })),vi.fn())).toThrow();
  expect(()=>nativeProjectsConfiguration('{not-json')).toThrow();
 });

 it('maps transport failures to the retained page/route status policy',()=>{
  expect(nativeProjectsFailure(new NativeProjectsError('NATIVE_PROJECTS_CONTEXT_CHANGED')))
    .toMatchObject({status:409,code:'WORK_CONTEXT_CHANGED'});
  expect(nativeProjectsFailure(new NativeProjectsError('NATIVE_PROJECTS_REQUEST_INVALID')))
    .toMatchObject({status:422,code:'PROJECTS_REQUEST_INVALID'});
  expect(nativeProjectsFailure(new NativeProjectsError('NATIVE_PROJECTS_AUTHORITY_INVALID')))
    .toMatchObject({status:503,code:'NATIVE_PROJECTS_UNAVAILABLE'});
  expect(nativeProjectsFailure(new NativeProjectsError('PROJECT_PACKAGE_CYCLE',409,'Reload current project.')))
    .toMatchObject({status:409,code:'PROJECT_PACKAGE_CYCLE'});
  expect(nativeProjectsFailure(new Error('other'))).toBeUndefined();
 });
});

describe('native Projects attachment intake transport',()=>{
 const headers=()=>new Headers({
  host:'acme.example.com',
  origin:'https://acme.example.com',
  cookie:'__Host-erpx-product=session',
  'x-erpx-context-company':'company',
  'x-erpx-context-assignment':'assignment',
  'x-erpx-context-revision':'7',
  'x-erpx-context-assignment-version':'3',
 });
 const client=(transport:Parameters<typeof createNativeProjectAttachmentClient>[1])=>createNativeProjectAttachmentClient(nativeProjectsConfiguration(config()),transport);
 const set={id:'set-1',targetType:'project',targetId:'project',componentKind:'record',componentRef:null,purposeKey:'project_document',expectedTargetVersion:4,policyVersion:1,classification:'internal',requiredCount:0,maxFiles:50,state:'draft',createdAt:10,updatedAt:10,links:[]};
 const scan={attempts:1,lastResult:'pending',lastError:null,signature:null,definitionUpdatedAt:null,scannedAt:null};
 const completion={uploadIntentId:'upload-1',attachmentLinkId:'link-1',attachmentSetId:'set-1',sourceId:'attachment-upload-1',state:'quarantined',status:'scan_pending',scan,replay:false};
 const uploadStatus={uploadIntentId:'upload-1',attachmentLinkId:'link-1',attachmentSetId:'set-1',sourceId:null,sourceState:null,linkState:'draft',status:'reserved',scan:{...scan,attempts:0,lastResult:null},bindable:false,scannedAt:null,expiresAt:9_000_000_000_000};

 it('forwards create, reserve, upload and status with exact paths and bounds',async()=>{
  const transport=vi.fn()
   .mockResolvedValueOnce(new Response(JSON.stringify({data:set,context}),{status:201,headers:{'content-type':'application/json'}}))
   .mockResolvedValueOnce(new Response(JSON.stringify({data:{uploadIntentId:'upload-1',attachmentLinkId:'link-1',uploadUrl:'/api/v1/holdings/acme/project-attachments/uploads/upload-1/content',expiresAt:9_000_000_000_000},context}),{status:201,headers:{'content-type':'application/json'}}))
   .mockResolvedValueOnce(new Response(JSON.stringify({data:completion,context}),{status:202,headers:{'content-type':'application/json'}}))
   .mockResolvedValueOnce(new Response(JSON.stringify({data:uploadStatus,context}),{status:200,headers:{'content-type':'application/json'}}));
  const native=client(transport);
  await expect(native.createSet(headers(),actor,{key:'create-key-0001',targetId:'project',purposeKey:'project_document',expectedTargetVersion:4}))
   .resolves.toMatchObject({id:'set-1',state:'draft'});
  const [createMethod,createUrl,createHeaders,createBody]=transport.mock.calls[0];
  expect(createMethod).toBe('POST');
  expect(createUrl.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/project-attachments/attachment-sets');
  expect(createHeaders.get('idempotency-key')).toBe('create-key-0001');
  expect(createHeaders.get('origin')).toBe('https://acme.example.com');
  expect(createHeaders.get('content-type')).toBe('application/json');
  expect(createHeaders.get('cookie')).toBe('__Host-erpx-product=session');
  expect(JSON.parse(new TextDecoder().decode(createBody))).toEqual({targetType:'project',targetId:'project',componentKind:'record',purposeKey:'project_document',expectedTargetVersion:4});

  await expect(native.reserveFile(headers(),actor,'set-1',{key:'reserve-key-0001',filename:'plan.pdf',mediaType:'application/pdf',bytes:5}))
   .resolves.toMatchObject({uploadIntentId:'upload-1',uploadUrl:'/api/v1/holdings/acme/attachment-sets/set-1/uploads/upload-1/content'});
  const [reserveMethod,reserveUrl,reserveHeaders,reserveBody]=transport.mock.calls[1];
  expect(reserveMethod).toBe('POST');
  expect(reserveUrl.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/project-attachments/attachment-sets/set-1/files');
  expect(reserveHeaders.get('idempotency-key')).toBe('reserve-key-0001');
  expect(JSON.parse(new TextDecoder().decode(reserveBody))).toEqual({filename:'plan.pdf',mediaType:'application/pdf',bytes:5});

  const bytes=new TextEncoder().encode('%PDF-');
  await expect(native.completeUpload(headers(),actor,'set-1','upload-1','application/pdf',bytes))
   .resolves.toMatchObject({status:'scan_pending',attachmentSetId:'set-1'});
  const [uploadMethod,uploadUrl,uploadHeaders,uploadBody]=transport.mock.calls[2];
  expect(uploadMethod).toBe('PUT');
  expect(uploadUrl.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/project-attachments/uploads/upload-1/content');
  expect(uploadHeaders.get('content-type')).toBe('application/pdf');
  expect(uploadHeaders.get('idempotency-key')).toBeNull();
  expect(new TextDecoder().decode(uploadBody)).toBe('%PDF-');

  await expect(native.uploadStatus(headers(),actor,'upload-1')).resolves.toMatchObject({status:'reserved',bindable:false});
  const [statusMethod,statusUrl,,statusBody]=transport.mock.calls[3];
  expect(statusMethod).toBe('GET');
  expect(statusUrl.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/project-attachments/uploads/upload-1/status');
  expect(statusBody.byteLength).toBe(0);
 });

 it('surfaces owner errors and rejects a mismatched receipt without fallback',async()=>{
  const conflict=vi.fn().mockResolvedValue(new Response(
   JSON.stringify({error:{code:'ATTACHMENT_TARGET_CHANGED',message:'The record changed. Refresh before adding files.'}}),
   {status:409,headers:{'content-type':'application/json'}},
  ));
  await expect(client(conflict).createSet(headers(),actor,{key:'create-key-0001',targetId:'project',purposeKey:'project_document',expectedTargetVersion:4}))
   .rejects.toMatchObject({status:409,code:'ATTACHMENT_TARGET_CHANGED'});

  const wrongSet=vi.fn().mockResolvedValue(new Response(
   JSON.stringify({data:{...completion,attachmentSetId:'set-2'},context}),
   {status:202,headers:{'content-type':'application/json'}},
  ));
  await expect(client(wrongSet).completeUpload(headers(),actor,'set-1','upload-1','application/pdf',new TextEncoder().encode('%PDF-')))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});

  const wrongStatus=vi.fn().mockResolvedValue(new Response(
   JSON.stringify({data:{...uploadStatus,uploadIntentId:'upload-2'},context}),
   {status:200,headers:{'content-type':'application/json'}},
  ));
  await expect(client(wrongStatus).uploadStatus(headers(),actor,'upload-1'))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});

  const changed=vi.fn().mockResolvedValue(new Response(
   JSON.stringify({data:set,context:{...context,revision:8}}),
   {status:201,headers:{'content-type':'application/json'}},
  ));
  await expect(client(changed).createSet(headers(),actor,{key:'create-key-0001',targetId:'project',purposeKey:'project_document',expectedTargetVersion:4}))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_CONTEXT_CHANGED'});

  const missing=headers();missing.delete('x-erpx-context-company');
  await expect(client(vi.fn()).createSet(missing,actor,{key:'create-key-0001',targetId:'project',purposeKey:'project_document',expectedTargetVersion:4}))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_CONTEXT_CHANGED'});
 });
});

describe('native Projects structure command transport',()=>{
 const headers=()=>new Headers({
  host:'acme.example.com',
  origin:'https://acme.example.com',
  cookie:'__Host-erpx-product=session',
  'idempotency-key':'command-key-0001',
  'x-erpx-context-company':'company',
  'x-erpx-context-assignment':'assignment',
  'x-erpx-context-revision':'7',
  'x-erpx-context-assignment-version':'3',
 });
 const client=(transport:Parameters<typeof createNativeProjectStructureClient>[1])=>createNativeProjectStructureClient(nativeProjectsConfiguration(config()),transport);
 const input={projectId:'project',key:'command-key-0001',body:{action:'assign-task',expectedVersion:4,taskId:'task',taskVersion:2,milestoneId:'milestone',milestoneVersion:1,bindingVersion:1,reason:'Reviewed current task and package.'}};
 const data={id:'project',version:5,status:'active',task_id:'task',binding_version:2};

 it('forwards the exact loopback structure path, key, origin, context and camel-case body',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data,context}));
  await expect(client(transport).command(headers(),actor,input)).resolves.toEqual({id:'project',version:5,status:'active',taskId:'task',bindingVersion:2});
  const [method,url,outgoing,body]=transport.mock.calls[0];
  expect(method).toBe('POST');
  expect(url.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/projects/project/structure');
  expect(outgoing.get('idempotency-key')).toBe('command-key-0001');
  expect(outgoing.get('origin')).toBe('https://acme.example.com');
  expect(outgoing.get('cookie')).toBe('__Host-erpx-product=session');
  expect(outgoing.get('x-erpx-context-company')).toBe('company');
  expect(outgoing.get('x-erpx-context-revision')).toBe('7');
  expect(outgoing.get('content-type')).toBe('application/json');
  expect(new TextDecoder().decode(body)).toBe(JSON.stringify(input.body));
 });

 it('surfaces a bounded owner denial and rejects receipts not bound to the command key',async()=>{
  const conflict=vi.fn().mockResolvedValue(new Response(
   JSON.stringify({error:{code:'PROJECT_HANDOFF_INCOMPLETE',message:'Close all work before handoff.'}}),
   {status:409,headers:{'content-type':'application/json'}},
  ));
  await expect(client(conflict).command(headers(),actor,input))
   .rejects.toMatchObject({code:'PROJECT_HANDOFF_INCOMPLETE',status:409});
  const wrongKey=vi.fn().mockResolvedValue(ok({data:{...data,id:'other'},context}));
  await expect(client(wrongKey).command(headers(),actor,input))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});
  const wrongBinding=vi.fn().mockResolvedValue(ok({data:{...data,binding_version:1},context}));
  await expect(client(wrongBinding).command(headers(),actor,input))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_RESPONSE_INVALID'});
 });

 it('requires the captured context headers, exact origin and unchanged response context',async()=>{
  const missing=headers();missing.delete('x-erpx-context-company');
  await expect(client(vi.fn()).command(missing,actor,input))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_CONTEXT_CHANGED'});
  const wrongOrigin=headers();wrongOrigin.set('origin','https://other.example.com');
  await expect(client(vi.fn()).command(wrongOrigin,actor,input))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_AUTHORITY_INVALID'});
  const changed=vi.fn().mockResolvedValue(ok({data,context:{...context,revision:8}}));
  await expect(client(changed).command(headers(),actor,input))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_CONTEXT_CHANGED'});
 });

 it('fails closed when the native structure configuration is absent',async()=>{
  const previous=process.env.ERPX_NATIVE_PROJECTS_CONFIG;
  delete process.env.ERPX_NATIVE_PROJECTS_CONFIG;
  try{
   await expect(nativeProjectStructureCommand(new Request('https://acme.example.com/structure',{headers:headers()}),actor,'acme','project','command-key-0001',input.body))
    .rejects.toMatchObject({code:'NATIVE_PROJECTS_UNAVAILABLE',status:503});
  }finally{
   if(previous!==undefined)process.env.ERPX_NATIVE_PROJECTS_CONFIG=previous;
  }
 });
});


describe('native Projects graph read (retire.projects.read-tail-followup)',()=>{
 const readerHeaders=()=>new Headers({
  host:'acme.example.com',origin:'https://acme.example.com',cookie:'__Host-erpx-product=session',
  'x-erpx-context-company':'company','x-erpx-context-assignment':'assignment',
  'x-erpx-context-revision':'7','x-erpx-context-assignment-version':'3',
 });
 const graphActor=()=>({
  userId:'user',holdingId:'h001',holdingSlug:'acme',companyId:'company',branchId:null,departmentId:null,
  assignmentId:'assignment',role:'owner',assignmentScope:'holding',scope:{kind:'holding'},
  authority:{revision:7,assignmentVersion:3},modules:['projects'],iam:{permissions:['records.read']},
 }) as any;
 const graph=()=>({project:{id:'project',company_id:'company',title:'A project',version:1},packages:[],tasks:[],actuals:[],edges:[],unassignedTasks:[],canReadCosts:false,isProjectOwner:true,totals:{approvedMinutes:0,costByCurrency:{}}});
 const ctx=(overrides:Record<string,unknown>={})=>({userId:'user',holdingId:'h001',companyId:'company',assignmentId:'assignment',assignmentVersion:3,revision:7,role:'owner',assignmentScopeKind:'holding',...overrides});
 afterEach(()=>{delete process.env.ERPX_NATIVE_PROJECTS_CONFIG;});
 const serveGraph=async(respond:(path:string,headers:Record<string,string|string[]|undefined>)=>{status:number;body:string})=>{
  const {createServer}=await import('node:http');
  const seen:Array<{url:string;headers:Record<string,string|string[]|undefined>}>= [];
  const server=createServer((req,res)=>{seen.push({url:req.url??'',headers:req.headers});const out=respond(req.url??'',req.headers);res.writeHead(out.status,{'content-type':'application/json'});res.end(out.body);});
  await new Promise<void>(resolveListen=>server.listen(0,'127.0.0.1',resolveListen));
  const port=(server.address() as any).port;
  process.env.ERPX_NATIVE_PROJECTS_CONFIG=JSON.stringify({privateBaseUrl:`http://127.0.0.1:${port}`,timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]});
  readerHeadersState.value=readerHeaders();
  const close=async()=>{delete process.env.ERPX_NATIVE_PROJECTS_CONFIG;await new Promise<void>((resolveClose,rejectClose)=>server.close(e=>e?rejectClose(e):resolveClose()));};
  return {seen,close};
 };

 it('forwards the exact mounted graph path and returns the native graph',async()=>{
  const {seen,close}=await serveGraph(()=>({status:200,body:JSON.stringify({data:graph(),context:ctx()})}));
  try{
   const result=await nativeProjectGraph(graphActor(),'project');
   expect(result).toMatchObject({project:{id:'project'},packages:[],canReadCosts:false});
   expect(seen[0]?.url).toBe('/api/v1/holdings/acme/projects/project/graph');
   expect(seen[0]?.headers['x-erpx-context-revision']).toBe('7');
   readerHeadersState.fail=true;
   await expect(nativeProjectGraph(graphActor(),'project')).rejects.toThrow('outside request scope');
   expect(seen).toHaveLength(1);
  }finally{readerHeadersState.fail=false;await close();}
 });

 it('rejects a changed native context with WORK_CONTEXT_CHANGED',async()=>{
  const {close}=await serveGraph(()=>({status:200,body:JSON.stringify({data:graph(),context:ctx({revision:8})})}));
  try{
   await expect(nativeProjectGraph(graphActor(),'project'))
    .rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED',status:409});
  }finally{await close();}
 });

 it('fails closed when native configuration is absent without issuing a request',async()=>{
  delete process.env.ERPX_NATIVE_PROJECTS_CONFIG;
  readerHeadersState.value=readerHeaders();
  await expect(nativeProjectGraph(graphActor(),'project'))
   .rejects.toMatchObject({code:'NATIVE_PROJECTS_UNAVAILABLE',status:503});
 });
});

describe('native Projects graph read over loopback',()=>{
 it('reads the mounted path from a real bounded native socket',async()=>{
  const {createServer}=await import('node:http');
  let path:string|undefined;
  const server=createServer((req,res)=>{path=req.url;res.writeHead(200,{'content-type':'application/json'});res.end(JSON.stringify({data:{project:{id:'project',company_id:'company',title:'A project',version:1},packages:[],tasks:[],actuals:[],edges:[],unassignedTasks:[],canReadCosts:false,isProjectOwner:true,totals:{approvedMinutes:0,costByCurrency:{}}},context:{userId:'user',holdingId:'h001',companyId:'company',assignmentId:'assignment',assignmentVersion:3,revision:7,role:'owner',assignmentScopeKind:'holding'}}));});
  await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));
  const port=(server.address() as any).port;
  if(port===44992){await new Promise<void>(resolve=>server.close(()=>resolve()));return;}
  process.env.ERPX_NATIVE_PROJECTS_CONFIG=JSON.stringify({privateBaseUrl:`http://127.0.0.1:${port}`,timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]});
  try{
   const headers=new Headers({host:'acme.example.com',origin:'https://acme.example.com','x-erpx-context-company':'company','x-erpx-context-assignment':'assignment','x-erpx-context-revision':'7','x-erpx-context-assignment-version':'3'});
   readerHeadersState.value=headers;
   const result=await nativeProjectGraph({userId:'user',holdingId:'h001',holdingSlug:'acme',companyId:'company',assignmentId:'assignment',role:'owner',assignmentScope:'holding',scope:{kind:'holding'},authority:{revision:7,assignmentVersion:3},modules:['projects'],iam:{permissions:['records.read']}} as any,'project');
   expect(result).toMatchObject({project:{id:'project'},packages:[]});
   expect(path).toBe('/api/v1/holdings/acme/projects/project/graph');
  }finally{
   delete process.env.ERPX_NATIVE_PROJECTS_CONFIG;
   await new Promise<void>(resolve=>server.close(()=>resolve()));
  }
 });
});
