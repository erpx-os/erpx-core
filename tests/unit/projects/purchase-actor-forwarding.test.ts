import {afterEach,describe,expect,test,vi} from 'vitest';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeRequest} from '@erpx/platform-runtime-server/public/native-http';
import {setNativeProjectReadTransportForTest} from '../../../modules/projects/server/src/adapters/native-projects-read';
vi.mock('@erpx/commercial-server/public/development-package-enforcement',()=>{const enforced=vi.fn(async()=>'enforced');return {projectsPackageEnforcementMode:enforced,supportPackageEnforcementMode:enforced,posPackageEnforcementMode:enforced,pmsPackageEnforcementMode:enforced,financePackageEnforcementMode:enforced,peoplePackageEnforcementMode:enforced,commercePackageEnforcementMode:enforced,assetsPackageEnforcementMode:enforced,manufacturingPackageEnforcementMode:enforced,learningPackageEnforcementMode:enforced,talentPackageEnforcementMode:enforced,legalPackageEnforcementMode:enforced,appsPackageEnforcementMode:enforced};});
vi.mock('@erpx/commercial-server/public/purchase-boundary-client',()=>({readPurchasedAccesses:vi.fn(async(_database:unknown,_mode:unknown,_companyId:unknown,capabilities:readonly string[])=>Object.fromEntries(capabilities.map(code=>[code,{newWork:false,settleExisting:false,history:true,revision:'test',codes:{'new-work':'GRANTED','settle-existing':'GRANTED',history:'GRANTED'}}]))),readPurchasedAccess:vi.fn(async()=>({newWork:false,settleExisting:false,history:true,revision:'test',codes:{'new-work':'GRANTED','settle-existing':'GRANTED',history:'GRANTED'}})),checkPurchasedCapability:vi.fn(async()=>undefined),primePurchaseBoundary:vi.fn(async()=>({before:[],after:[],observe:undefined})),purchaseCommandBoundary:vi.fn(()=>({before:[],after:[],observe:undefined})),runPurchaseBoundary:vi.fn(async()=>[]),companyPurchaseReadLocks:vi.fn(()=>[]),holdingPurchaseReadLocks:vi.fn(()=>[]),observePurchaseResults:vi.fn(()=>undefined),purchaseCommandFailure:vi.fn(()=>null)}));
vi.mock('@erpx/workflow-server/public/command-guards',()=>({workContextGuards:vi.fn(()=>[]),financialConstraintError:vi.fn(()=>null)}));
vi.mock('@erpx/identity-access-server/public/iam-store',()=>({iamMutationGuards:vi.fn(()=>[]),iamRole:vi.fn(async()=>null),iamRoles:vi.fn(async()=>[]),loadIamAuthority:vi.fn(async()=>null)}));
vi.mock('@erpx/workflow-server/public/command-assertion-effects',()=>({clearWorkflowCommandAssertions:vi.fn(()=>({run:async()=>({results:[],success:true,meta:{changes:0,duration:0}})}))}));
vi.mock('@erpx/finance-server/public/finance-transactions',()=>({flushFinanceDeferredEffects:vi.fn(async()=>undefined),financeTransaction:vi.fn(async()=>null),financeOwnedTransaction:vi.fn(async()=>null),financeDeferredEffectStatements:vi.fn(()=>[])}));
import {inProjectOwnerUnit,readReceiptOperation,requireProjectPurchasedRead,withProjectPurchasedCommand} from '@erpx/projects-server/adapters/purchases';
process.env.ERPX_NATIVE_PROJECTS_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3198',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]});
const actor={companyId:'company-1',userId:'user-1',assignmentId:'assignment-1',role:'holding_owner',branchId:null,departmentId:null} as unknown as StaffActor;
let row:unknown={operation:'create'},mode='ok';
const rowsByKind:Record<string,unknown>={};
const seen:Array<{kind:string,values:unknown[],headers:Headers}>=[];
function fakeDb():SqlDatabase{
 const prepare=(kind:string)=>{const resolved=kind in rowsByKind?rowsByKind[kind]:row;const statement={bind:()=>statement,first:async()=>resolved,all:async()=>({results:resolved?[resolved]:[],success:true,meta:{changes:0,duration:0,last_row_id:0}}),run:async()=>({results:[],success:true,meta:{changes:0,duration:0,last_row_id:0}}),raw:async()=>[] as unknown[]};return statement;};
 const database={prepare,batch:async()=>[],exec:async()=>({count:0,duration:0}),transaction:async(action:(unit:SqlDatabase)=>Promise<unknown>)=>action(database as unknown as SqlDatabase)};
 return database as unknown as SqlDatabase;
}
function stub(){
 setNativeProjectReadTransportForTest(async(_url,init)=>{
  const body=JSON.parse(String(init.body)) as {kind:string,values:unknown[]};seen.push({kind:body.kind,values:body.values,headers:new Headers(init.headers)});
  const coded=()=>new Response(JSON.stringify({error:{code:'PROJECT_TEST_CODED',message:'coded'}}),{status:403,headers:{'content-type':'application/json'}}),uncoded=()=>new Response(JSON.stringify({}),{status:403,headers:{'content-type':'application/json'}});
  if(mode==='coded')return coded();
  if(mode==='uncoded')return uncoded();
  if(mode==='down')throw new Error('down');
  if(body.kind==='projects_rd_purchase_source'){
   if(mode==='source-coded')return coded();
   if(mode==='source-uncoded')return uncoded();
   if(mode==='source-down')throw new Error('down');
  }
  if(body.kind.startsWith('projects_rd_purchase_target_')){
   if(mode==='target-coded')return coded();
   if(mode==='target-uncoded')return uncoded();
   if(mode==='target-down')throw new Error('down');
  }
  return new Response(JSON.stringify({data:{statements:[{sql:body.kind,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
 });
}
function expectActor(headers:Headers){
 expect(headers.get('x-erpx-context-company')).toBe(actor.companyId);
 expect(headers.get('x-erpx-context-user')).toBe(actor.userId);
 expect(headers.get('x-erpx-context-assignment')).toBe(actor.assignmentId);
 expect(headers.get('x-erpx-context-role')).toBe(actor.role);
}
afterEach(()=>{seen.length=0;mode='ok';row={operation:'create'};for(const kind of Object.keys(rowsByKind))delete rowsByKind[kind];setNativeProjectReadTransportForTest(nativeRequest);vi.clearAllMocks();});
describe('Projects purchase receipt actor forwarding',()=>{
 test('readReceiptOperation sends the full actor context and positional binds',async()=>{
  stub();await expect(readReceiptOperation(fakeDb(),actor,'key-1')).resolves.toEqual({operation:'create'});
  expect(seen).toHaveLength(1);expect(seen[0]!.kind).toBe('projects_rd_command_receipt_operation');expect(seen[0]!.values).toEqual(['key-1','user-1','company-1']);expectActor(seen[0]!.headers);
 });
 test('a coded receipt read failure passes through unchanged, never null',async()=>{
  stub();mode='coded';await expect(readReceiptOperation(fakeDb(),actor,'key-1')).rejects.toMatchObject({status:403,code:'PROJECT_TEST_CODED'});expectActor(seen[0]!.headers);
 });
 test('an uncoded receipt read failure keeps the fallback code, never null',async()=>{
  stub();mode='uncoded';await expect(readReceiptOperation(fakeDb(),actor,'key-1')).rejects.toMatchObject({status:403,code:'PROJECTS_NATIVE_READ_FAILED'});
 });
 test('a transport failure fails closed as unavailable, never null',async()=>{
  stub();mode='down';await expect(readReceiptOperation(fakeDb(),actor,'key-1')).rejects.toMatchObject({status:503,code:'PROJECTS_NATIVE_READ_UNAVAILABLE'});
 });
});
describe('Projects purchase source and target actor forwarding',()=>{
 const sourceRow={id:'project-1',company_id:'company-1',branch_id:null,department_id:null,owner_user_id:'user-1'};
 function purchaseRows(){
  rowsByKind['projects_rd_purchase_assignment_authority']={allowed:true};
  rowsByKind['projects_rd_purchase_source']=sourceRow;
  rowsByKind['projects_rd_purchase_target_milestone']={project_id:'project-1',id:'milestone-1'};
  rowsByKind['projects_rd_command_receipt_operation']={operation:'unrelated-operation'};
 }
 function targetCommand(){return {key:'command-1',operations:['create_project'],projectId:'project-1',purpose:'new-work' as const,existing:true,target:{kind:'milestone' as const,id:'milestone-1'}};}
 test('requireProjectPurchasedRead sends the actor on authority and source reads',async()=>{
  stub();purchaseRows();
  await expect(requireProjectPurchasedRead(fakeDb(),actor,'project-1')).resolves.toEqual({newWork:false,settleExisting:false,history:true,revision:'test'});
  expect(seen.map(s=>s.kind)).toEqual(['projects_rd_purchase_assignment_authority','projects_rd_purchase_source']);
  expect(seen[0]!.values).toEqual(['assignment-1','user-1','holding_owner','records.read','company-1',null,null]);expectActor(seen[0]!.headers);
  expect(seen[1]!.values).toEqual(['project-1','company-1',true,'user-1','user-1']);expectActor(seen[1]!.headers);
 });
 test('a missing source row after a successful authority read is PROJECT_NOT_FOUND',async()=>{
  stub();purchaseRows();rowsByKind['projects_rd_purchase_source']=null;
  await expect(requireProjectPurchasedRead(fakeDb(),actor,'project-1')).rejects.toMatchObject({status:404,code:'PROJECT_NOT_FOUND'});
  expect(seen.map(s=>s.kind)).toEqual(['projects_rd_purchase_assignment_authority','projects_rd_purchase_source']);expectActor(seen[1]!.headers);
 });
 test('a coded source read failure rejects with its code, never PROJECT_NOT_FOUND',async()=>{
  stub();purchaseRows();mode='source-coded';
  await expect(requireProjectPurchasedRead(fakeDb(),actor,'project-1')).rejects.toMatchObject({status:403,code:'PROJECT_TEST_CODED'});
  const source=seen.find(s=>s.kind==='projects_rd_purchase_source');expect(source!.values).toEqual(['project-1','company-1',true,'user-1','user-1']);expectActor(source!.headers);
 });
 test('an uncoded source read failure keeps the fallback code, never PROJECT_NOT_FOUND',async()=>{
  stub();purchaseRows();mode='source-uncoded';
  await expect(requireProjectPurchasedRead(fakeDb(),actor,'project-1')).rejects.toMatchObject({status:403,code:'PROJECTS_NATIVE_READ_FAILED'});
  const source=seen.find(s=>s.kind==='projects_rd_purchase_source');expect(source!.values).toEqual(['project-1','company-1',true,'user-1','user-1']);expectActor(source!.headers);
 });
 test('a transport failure on the source read fails closed as unavailable, never PROJECT_NOT_FOUND',async()=>{
  stub();purchaseRows();mode='source-down';
  await expect(requireProjectPurchasedRead(fakeDb(),actor,'project-1')).rejects.toMatchObject({status:503,code:'PROJECTS_NATIVE_READ_UNAVAILABLE'});
  const source=seen.find(s=>s.kind==='projects_rd_purchase_source');expect(source!.values).toEqual(['project-1','company-1',true,'user-1','user-1']);expectActor(source!.headers);
 });
 test('withProjectPurchasedCommand sends the actor on both milestone target images',async()=>{
  stub();purchaseRows();
  await expect(inProjectOwnerUnit(fakeDb(),actor.companyId,unit=>withProjectPurchasedCommand(unit,actor,targetCommand(),async()=>'done'))).resolves.toBe('done');
  const targets=seen.filter(s=>s.kind==='projects_rd_purchase_target_milestone');expect(targets).toHaveLength(2);
  for(const target of targets){expect(target.values).toEqual(['company-1','milestone-1']);expectActor(target.headers);}
  const sources=seen.filter(s=>s.kind==='projects_rd_purchase_source');expect(sources).toHaveLength(2);
  for(const source of sources){expect(source.values).toEqual(['project-1','company-1',true,'user-1','user-1']);expectActor(source.headers);}
 });
 test('a coded target read failure rejects with its code, never PROJECT_SOURCE_CHANGED',async()=>{
  stub();purchaseRows();mode='target-coded';
  await expect(inProjectOwnerUnit(fakeDb(),actor.companyId,unit=>withProjectPurchasedCommand(unit,actor,targetCommand(),async()=>'done'))).rejects.toMatchObject({status:403,code:'PROJECT_TEST_CODED'});
  const target=seen.find(s=>s.kind==='projects_rd_purchase_target_milestone');expect(target!.values).toEqual(['company-1','milestone-1']);expectActor(target!.headers);
 });
 test('an uncoded target read failure keeps the fallback code, never PROJECT_SOURCE_CHANGED',async()=>{
  stub();purchaseRows();mode='target-uncoded';
  await expect(inProjectOwnerUnit(fakeDb(),actor.companyId,unit=>withProjectPurchasedCommand(unit,actor,targetCommand(),async()=>'done'))).rejects.toMatchObject({status:403,code:'PROJECTS_NATIVE_READ_FAILED'});
  const target=seen.find(s=>s.kind==='projects_rd_purchase_target_milestone');expect(target!.values).toEqual(['company-1','milestone-1']);expectActor(target!.headers);
 });
 test('a transport failure on the target read fails closed as unavailable, never PROJECT_SOURCE_CHANGED',async()=>{
  stub();purchaseRows();mode='target-down';
  await expect(inProjectOwnerUnit(fakeDb(),actor.companyId,unit=>withProjectPurchasedCommand(unit,actor,targetCommand(),async()=>'done'))).rejects.toMatchObject({status:503,code:'PROJECTS_NATIVE_READ_UNAVAILABLE'});
  const target=seen.find(s=>s.kind==='projects_rd_purchase_target_milestone');expect(target!.values).toEqual(['company-1','milestone-1']);expectActor(target!.headers);
 });
});
