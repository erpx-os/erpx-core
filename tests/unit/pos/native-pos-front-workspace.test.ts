import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
import {nativePosFrontWorkspace,validPosFrontWorkspace} from '../../../modules/pos/ui/src/adapters/server/native-pos-workspace';
import {startNativeTransport,type NativeTransport} from '../../support/native-transport/server';
const previous=process.env.ERPX_NATIVE_POS_CASH_CONFIG;
let server:NativeTransport;
const actor={userId:'cashier',holdingId:'h001',holdingSlug:'acme',companyId:'company',branchId:null,departmentId:null,assignmentId:'assignment',authority:{revision:7,assignmentVersion:4},scope:{kind:'holding'}};
const context={userId:'cashier',holdingId:'h001',companyId:'company',assignmentId:'assignment',revision:7,assignmentVersion:4};
const incoming=new Headers({host:'acme.example.test',origin:'https://acme.example.test',cookie:'__Host-erpx-product=synthetic-session'});
function data():Record<string,unknown> {
  return {
    hotelLinks:[],currency:null,salesPage:null,permissions:{'pos.read':true,'pos.sell':true,'pos.kitchen':false,'pos.approve':false},userId:'cashier',settings:null,commerce:null,
    availableTenderMethods:['cash','transfer'],roomChargeEnabled:false,registers:[],products:[],warehouses:[],shifts:[],tables:[],sales:[],sale:null,taxDocumentInvoiceId:null,lines:[],payments:[],transferEvidence:[],roomCharge:null,roomChargeStays:[],kitchen:[],refunds:[],cashMovements:[],stock:[],jobs:[],reports:[],paymentMix:[],companyName:'Acme',bankTransactions:[],customers:[],receipt:null,companyId:'company',branchId:null,branches:[],dayCloses:[],accounts:[],charts:[],bankAccounts:[],settlementConnection:null,connection:null,settlements:[],frontSetup:{hasProducts:false,accountingReady:false,blockedRegisters:[]},frontReady:false,purchases:null,
  };
}
beforeEach(async()=>{
  server=await startNativeTransport();
  process.env.ERPX_NATIVE_POS_CASH_CONFIG=JSON.stringify({privateBaseUrl:server.baseUrl,timeoutMs:1000,holdings:[{origin:'https://acme.example.test',holdingSlug:'acme',holdingId:'h001'}]});
});
afterEach(async()=>{
  await server.close();
  if(previous===undefined)delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;else process.env.ERPX_NATIVE_POS_CASH_CONFIG=previous;
});
describe('complete native POS front workspace',()=>{
  it('uses the native front endpoint and exact authenticated Company context',async()=>{
    const payload=data();server.enqueueJson({data:payload,context});
    await expect(nativePosFrontWorkspace(actor as never,incoming,new URLSearchParams({tab:'sale',q:'Sushi',cursor:''}))).resolves.toEqual(payload);
    expect(server.requests).toHaveLength(1);
    expect(server.requests[0]!.url).toBe('/api/v1/holdings/acme/pos/front-workspace?q=Sushi&tab=sale');
    expect(server.requests[0]!.headers.host).toBe('acme.example.test');
    expect(server.requests[0]!.headers['x-erpx-context-company']).toBe('company');
    expect(server.requests[0]!.headers.cookie).toBe('__Host-erpx-product=synthetic-session');
  });
  it('fails closed without a configured native service',async()=>{
    delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;
    await expect(nativePosFrontWorkspace(actor as never,incoming,new URLSearchParams())).rejects.toMatchObject({code:'NATIVE_POS_FRONT_WORKSPACE_UNAVAILABLE',status:503});
    expect(server.requests).toHaveLength(0);
  });
  it('rejects partial projections, leaked costs and unsafe numbers',async()=>{
    expect(validPosFrontWorkspace(data())).toBe(true);
    const partial=data();delete partial.products;expect(validPosFrontWorkspace(partial)).toBe(false);
    const leaked=data();leaked.products=[{id:'p',cost_minor:100}];expect(validPosFrontWorkspace(leaked)).toBe(false);
    const unsafe=data();unsafe.lines=[{quantity_milli:Number.MAX_SAFE_INTEGER+1}];expect(validPosFrontWorkspace(unsafe)).toBe(false);
    const privateAccounts=data();privateAccounts.accounts=[{id:'bank'}];expect(validPosFrontWorkspace(privateAccounts)).toBe(false);
    const privateRegisters=data();privateRegisters.frontSetup={hasProducts:false,accountingReady:false,blockedRegisters:[{accounts_json:'private'}]};expect(validPosFrontWorkspace(privateRegisters)).toBe(false);
    server.enqueueJson({data:partial,context});
    await expect(nativePosFrontWorkspace(actor as never,incoming,new URLSearchParams())).rejects.toMatchObject({code:'NATIVE_POS_FRONT_WORKSPACE_RESPONSE_INVALID'});
  });
  it('rejects a changed context and forwards native failures without a TS fallback',async()=>{
    server.enqueueJson({data:data(),context:{...context,companyId:'another'}});
    await expect(nativePosFrontWorkspace(actor as never,incoming,new URLSearchParams())).rejects.toMatchObject({code:'NATIVE_POS_WORKSPACE_CONTEXT_CHANGED'});
    server.enqueueJson({error:{code:'POS_HOTEL_WORKSPACE_UNAVAILABLE'}},{status:503});
    await expect(nativePosFrontWorkspace(actor as never,incoming,new URLSearchParams())).rejects.toMatchObject({code:'POS_HOTEL_WORKSPACE_UNAVAILABLE',status:503});
    expect(server.requests).toHaveLength(2);
  });
  it('forwards a nonempty cursor and Finance source request to the native front endpoint',async()=>{
    const payload=data();
    server.enqueueJson({data:payload,context});
    await expect(nativePosFrontWorkspace(actor as never,incoming,new URLSearchParams('tab=history&cursor=next-page'))).resolves.toEqual(payload);
    expect(server.requests[0]!.url).toContain('cursor=next-page');
    server.enqueueJson({data:payload,context});
    await expect(nativePosFrontWorkspace(actor as never,incoming,new URLSearchParams('finance=1'))).resolves.toEqual(payload);
    expect(server.requests[1]!.url).toContain('finance=1');
  });
});
