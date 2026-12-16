import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
import {nativePosBackofficeWorkspace,validPosBackofficeWorkspace} from '../../../modules/pos/ui/src/adapters/server/native-pos-workspace';
import {startNativeTransport,type NativeTransport} from '../../support/native-transport/server';
const previous=process.env.ERPX_NATIVE_POS_CASH_CONFIG;
let server:NativeTransport;
const actor={userId:'configurator',holdingId:'h004',holdingSlug:'ezze',companyId:'ezze-co',branchId:null,departmentId:null,assignmentId:'assignment',authority:{revision:7,assignmentVersion:4},scope:{kind:'holding'}};
const context={...actor,revision:7,assignmentVersion:4};
const incoming=new Headers({host:'ezze.example.test',origin:'https://ezze.example.test',cookie:'__Host-erpx-product=synthetic-session'});
const permissionNames=['pos.read','pos.sell','pos.kitchen','pos.approve','pos.configure','pos.accounting.prepare','pos.accounting.approve','pos.payments.configure','pos.reports','finance.read','finance.write','finance.approve','pms.approve'];
function data():Record<string,unknown>{
 const result:Record<string,unknown>={companyId:'ezze-co',branchId:null,userId:'configurator',companyName:'Ezze',currency:'USD',settings:{enabled:true,currency:'USD',timezone:'America/Los_Angeles',version:3},commerce:null,connection:null,settlementConnection:null,roomChargeEnabled:false,permissions:Object.fromEntries(permissionNames.map(p=>[p,p==='pos.configure'])),purchases:null};
 for(const key of ['hotelLinks','registers','products','warehouses','shifts','tables','sales','lines','payments','transferEvidence','roomChargeStays','kitchen','refunds','cashMovements','stock','jobs','reports','paymentMix','bankTransactions','customers','branches','dayCloses','accounts','charts','bankAccounts','settlements','availableTenderMethods'])result[key]=[];
 for(const key of ['salesPage','sale','taxDocumentInvoiceId','roomCharge','receipt','frontSetup','frontReady'])result[key]=null;
 return result;
}
beforeEach(async()=>{server=await startNativeTransport();process.env.ERPX_NATIVE_POS_CASH_CONFIG=JSON.stringify({privateBaseUrl:server.baseUrl,timeoutMs:1000,holdings:[{origin:'https://ezze.example.test',holdingSlug:'ezze',holdingId:'h004'}]});});
afterEach(async()=>{await server.close();if(previous===undefined)delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;else process.env.ERPX_NATIVE_POS_CASH_CONFIG=previous;});
describe('complete native POS backoffice workspace',()=>{
 it.each(['settings','reports'])('reads %s from the native endpoint with authenticated Company and normal session',async tab=>{
  const payload=data();server.enqueueJson({data:payload,context});
  await expect(nativePosBackofficeWorkspace(actor as never,incoming,new URLSearchParams({tab,finance:'1'}))).resolves.toEqual(payload);
  expect(server.requests[0]!.url).toBe('/api/v1/holdings/ezze/pos/backoffice-workspace?tab='+tab+'&finance=1');
  expect(server.requests[0]!.headers['x-erpx-context-company']).toBe('ezze-co');
  expect(server.requests[0]!.headers.cookie).toBe('__Host-erpx-product=synthetic-session');
 });
 it('rejects missing native service, unsupported selections and native failures without fallback',async()=>{
  await expect(nativePosBackofficeWorkspace(actor as never,incoming,new URLSearchParams({tab:'history'}))).rejects.toMatchObject({code:'NATIVE_POS_BACKOFFICE_QUERY_INVALID'});
  delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;
  await expect(nativePosBackofficeWorkspace(actor as never,incoming,new URLSearchParams({tab:'settings'}))).rejects.toMatchObject({code:'NATIVE_POS_BACKOFFICE_WORKSPACE_UNAVAILABLE',status:503});
  expect(server.requests).toHaveLength(0);
 });
 it('allows authorized posting fields but rejects secret payloads, unsafe money and partial contracts',()=>{
  const payload=data();(payload.permissions as Record<string,boolean>)['pos.accounting.prepare']=true;payload.accounts=[{id:'bank',chart_id:'chart'}];payload.commerce={currency:'USD',chart_id:'chart'};
  expect(validPosBackofficeWorkspace(payload)).toBe(true);
  for(const key of ['secret_json','payload_json','details_json','access_token','client_secret']){const leaked=data();leaked.connection={[key]:'private'};expect(validPosBackofficeWorkspace(leaked)).toBe(false);}
  const unsafe=data();unsafe.reports=[{total_minor:Number.MAX_SAFE_INTEGER+1}];expect(validPosBackofficeWorkspace(unsafe)).toBe(false);
  const partial=data();delete partial.products;expect(validPosBackofficeWorkspace(partial)).toBe(false);
 });
 it('preserves selected receipt and report read identity on the native request',async()=>{
  const payload=data();(payload.permissions as Record<string,boolean>)['pos.read']=true;payload.sale={id:'sale',version:3,state:'completed'};payload.lines=[{id:'line',sale_id:'sale',quantity_milli:1000}];payload.payments=[{id:'payment',sale_id:'sale',amount_minor:1095}];payload.taxDocumentInvoiceId='invoice';server.enqueueJson({data:payload,context});
  await expect(nativePosBackofficeWorkspace(actor as never,incoming,new URLSearchParams({tab:'reports',sale:'sale',q:'receipt',cursor:'read-identity'}))).resolves.toEqual(payload);
  expect(server.requests[0]!.url).toBe('/api/v1/holdings/ezze/pos/backoffice-workspace?tab=reports&sale=sale&q=receipt&cursor=read-identity');
 });
 it('rejects a changed role revision, wrong branch and malformed configured result',async()=>{
  server.enqueueJson({data:data(),context:{...context,revision:8}});
  await expect(nativePosBackofficeWorkspace(actor as never,incoming,new URLSearchParams({tab:'settings'}))).rejects.toMatchObject({code:'NATIVE_POS_WORKSPACE_CONTEXT_CHANGED'});
  server.enqueueJson({data:{...data(),branchId:'other'},context});
  await expect(nativePosBackofficeWorkspace(actor as never,incoming,new URLSearchParams({tab:'settings'}))).rejects.toMatchObject({code:'NATIVE_POS_BACKOFFICE_RESPONSE_INVALID'});
  server.enqueueJson({error:{code:'PERMISSION_REQUIRED',message:'No current settings duty.'}},{status:403});
  await expect(nativePosBackofficeWorkspace(actor as never,incoming,new URLSearchParams({tab:'settings'}))).rejects.toMatchObject({code:'PERMISSION_REQUIRED',status:403});
 });
});
