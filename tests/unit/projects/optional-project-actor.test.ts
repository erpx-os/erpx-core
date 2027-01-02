import {afterEach,beforeEach,describe,expect,test,vi} from 'vitest';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeRequest} from '@erpx/platform-runtime-server/public/native-http';
import {setNativeProjectReadTransportForTest} from '../../../modules/projects/server/src/adapters/native-projects-read';
vi.mock('@erpx/projects-server/adapters/purchases',()=>({projectPurchaseControls:vi.fn(async()=>({'projects.wbs':{newWork:false,settleExisting:false,history:true,revision:'test'}}))}));
vi.mock('@erpx/projects-server/adapters/staff-projects',()=>({listProjects:vi.fn(async()=>[{id:'project-1'}])}));
vi.mock('@erpx/identity-access-server/public/beta-access',()=>({betaAccess:vi.fn(async()=>false)}));
import {projectPurchaseControls} from '@erpx/projects-server/adapters/purchases';
import {optionalProjectOptions} from '@erpx/projects-server/public/optional-project-options';
process.env.ERPX_NATIVE_PROJECTS_CONFIG=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3198',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]});
const actor={companyId:'company-1',userId:'user-1',assignmentId:'assignment-1',role:'holding_owner',branchId:null,departmentId:null} as unknown as StaffActor;
let row:unknown={allowed:true},mode='ok';
const seen:Array<{kind:string,values:unknown[],headers:Headers}>=[];const controls=vi.mocked(projectPurchaseControls);
function setHistory(history:boolean){controls.mockResolvedValue({'projects.wbs':{newWork:false,settleExisting:false,history,revision:'test'}} as Awaited<ReturnType<typeof projectPurchaseControls>>);}
function fakeDb():SqlDatabase{
 const statement={bind:()=>statement,first:async()=>row,all:async()=>({results:row?[row]:[],success:true,meta:{changes:0,duration:0,last_row_id:0}}),run:async()=>({results:[],success:true,meta:{changes:0,duration:0,last_row_id:0}}),raw:async()=>[] as unknown[]};
 const database={prepare:()=>statement,batch:async()=>[],exec:async()=>({count:0,duration:0}),transaction:async(action:(unit:SqlDatabase)=>Promise<unknown>)=>action(database as unknown as SqlDatabase)};
 return database as unknown as SqlDatabase;
}
function stub(){
 setNativeProjectReadTransportForTest(async(_url,init)=>{
  const body=JSON.parse(String(init.body)) as {kind:string,values:unknown[]};seen.push({kind:body.kind,values:body.values,headers:new Headers(init.headers)});
  if(mode==='coded')return new Response(JSON.stringify({error:{code:'PROJECT_TEST_CODED',message:'coded'}}),{status:403,headers:{'content-type':'application/json'}});
  if(mode==='uncoded')return new Response(JSON.stringify({}),{status:403,headers:{'content-type':'application/json'}});
  if(mode==='down')throw new Error('down');
  return new Response(JSON.stringify({data:{statements:[{sql:'SELECT ?',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
 });
}
function expectActor(headers:Headers){
 expect(headers.get('x-erpx-context-company')).toBe(actor.companyId);
 expect(headers.get('x-erpx-context-user')).toBe(actor.userId);
 expect(headers.get('x-erpx-context-assignment')).toBe(actor.assignmentId);
 expect(headers.get('x-erpx-context-role')).toBe(actor.role);
}
beforeEach(()=>{controls.mockClear();setHistory(true);});
afterEach(()=>{seen.length=0;mode='ok';row={allowed:true};setNativeProjectReadTransportForTest(nativeRequest);vi.clearAllMocks();});
describe('Strict optional Project options actor forwarding',()=>{
 test('strict options send the full actor context on both readiness reads',async()=>{
  stub();await expect(optionalProjectOptions(fakeDb(),actor,{strictProduct:true})).resolves.toEqual([{id:'project-1'}]);
  expect(seen.map(s=>s.kind)).toEqual(['projects_rd_optional_project_reference','projects_rd_optional_project_reference']);
  for(const s of seen){expect(s.values).toEqual(['company-1']);expectActor(s.headers);}
 });
 test('no purchased history is the only legitimate empty result and never reads readiness',async()=>{
  stub();setHistory(false);await expect(optionalProjectOptions(fakeDb(),actor,{strictProduct:true})).resolves.toEqual([]);expect(seen).toHaveLength(0);
 });
 test('a missing readiness row is empty, distinct from a failed readiness read',async()=>{
  stub();row=null;await expect(optionalProjectOptions(fakeDb(),actor,{strictProduct:true})).resolves.toEqual([]);expect(seen.map(s=>s.kind)).toEqual(['projects_rd_optional_project_reference']);expectActor(seen[0]!.headers);
 });
 test('a readiness row that does not allow is empty, distinct from a failed readiness read',async()=>{
  stub();row={allowed:false};await expect(optionalProjectOptions(fakeDb(),actor,{strictProduct:true})).resolves.toEqual([]);expect(seen.map(s=>s.kind)).toEqual(['projects_rd_optional_project_reference']);expect(seen[0]!.values).toEqual(['company-1']);expectActor(seen[0]!.headers);
 });
 test('a coded readiness failure rejects with its code, never empty',async()=>{
  stub();mode='coded';await expect(optionalProjectOptions(fakeDb(),actor,{strictProduct:true})).rejects.toMatchObject({status:403,code:'PROJECT_TEST_CODED'});expectActor(seen[0]!.headers);
 });
 test('an uncoded readiness failure keeps the fallback code, never empty',async()=>{
  stub();mode='uncoded';await expect(optionalProjectOptions(fakeDb(),actor,{strictProduct:true})).rejects.toMatchObject({status:403,code:'PROJECTS_NATIVE_READ_FAILED'});
 });
 test('a transport failure fails closed as unavailable, never empty',async()=>{
  stub();mode='down';await expect(optionalProjectOptions(fakeDb(),actor,{strictProduct:true})).rejects.toMatchObject({status:503,code:'PROJECTS_NATIVE_READ_UNAVAILABLE'});
 });
});
