import {describe,it,expect,vi,afterEach,beforeEach} from 'vitest';
vi.mock('server-only',()=>({}));
import {
  createNativePosCashClient,
  nativePosCashAvailable,
  nativePosCashConfiguration,
  NativePosCashError,
  type NativePosCashActor,
  type NativePosCashTransport,
} from '../../../modules/pos/ui/src/adapters/server/native-pos-cash';
import {
  nativePosWorkspace,
} from '../../../modules/pos/ui/src/adapters/server/native-pos-workspace';
import {startNativeTransport,type NativeTransport} from '../../support/native-transport/server';

const config=(overrides:Record<string,unknown>={})=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44994',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  ...overrides,
});
const incoming=(overrides:Record<string,string>={})=>new Headers({
  host:'acme.example.com',
  origin:'https://acme.example.com',
  cookie:'__Host-erpx-product=session',
  ...overrides,
});
const actor:NativePosCashActor={
  userId:'user',holdingId:'h001',holdingSlug:'acme',companyId:'company',
  branchId:'branch',departmentId:null,assignmentId:'assignment',role:'cashier',
  assignmentScope:'branch',scope:{kind:'branch',branchSlug:'north'},
  authority:{revision:7,assignmentVersion:3},
  modules:['pos'],iam:{permissions:['pos.sell']},
};
const context={userId:'user',holdingId:'h001',companyId:'company',branchId:'branch',
  departmentId:null,branchSlug:'north',departmentSlug:null,assignmentId:'assignment',
  assignmentVersion:3,revision:7,role:'cashier',assignmentScopeKind:'branch',
  modules:['pos'],permissions:['pos.sell'],expiresAt:9_007_199_254_740_991};
const body=JSON.stringify({id:'shift-1',expectedVersion:3,amountMinor:50000,reason:'Opening float'});
const receipt={id:'0f8fad5b-d9cb-469f-a165-70867728950e'};
const ok=(value:unknown)=>new Response(JSON.stringify(value),{status:200,headers:{'content-type':'application/json'}});

describe('native POS cash command transport',()=>{
 it('forwards the exact Holding, session, context and original command body',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:receipt,context}));
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
  const result=await client.cash(incoming(),actor,'cash-command-0001',body);
  expect(result).toEqual(receipt);
  const [method,url,headers,sent]=transport.mock.calls[0];
  expect(method).toBe('POST');
  expect(url.toString()).toBe('http://127.0.0.1:44994/api/v1/holdings/acme/pos/cash/create');
  expect(headers.get('host')).toBe('acme.example.com');
  expect(headers.get('origin')).toBe('https://acme.example.com');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('idempotency-key')).toBe('cash-command-0001');
  expect(headers.get('content-type')).toBe('application/json');
  expect(headers.get('x-erpx-context-user')).toBe('user');
  expect(headers.get('x-erpx-context-holding')).toBe('h001');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('x-erpx-context-assignment')).toBe('assignment');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(headers.get('x-erpx-workspace-branch')).toBe('north');
  expect(JSON.parse(sent)).toEqual(JSON.parse(body));
 });

 it('surfaces a bounded owner error with status, code and message',async()=>{
  const transport=vi.fn().mockResolvedValue(new Response(
    JSON.stringify({error:{code:'POS_VERSION_CONFLICT',message:'Load the latest data.'}}),
    {status:409,headers:{'content-type':'application/json'}},
  ));
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
  await expect(client.cash(incoming(),actor,'cash-command-0001',body)).rejects.toMatchObject({
    code:'POS_VERSION_CONFLICT',status:409,message:'Load the latest data.',
  });
 });

 it('rejects malformed commands, authority and response shapes before returning success',async()=>{
  const client=(value:unknown)=>createNativePosCashClient(
    nativePosCashConfiguration(config()),
    vi.fn().mockResolvedValue(ok(value)),
  );
  await expect(client({data:receipt,context:{...context,revision:8}})
    .cash(incoming(),actor,'cash-command-0001',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_CONTEXT_CHANGED'});
  await expect(client({data:{...receipt,version:4},context})
    .cash(incoming(),actor,'cash-command-0001',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
  await expect(client({data:{id:'not-a-uuid'},context})
    .cash(incoming(),actor,'cash-command-0001',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
  await expect(client({data:receipt,context,extra:true})
    .cash(incoming(),actor,'cash-command-0001',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
  await expect(client({data:receipt,context})
    .cash(incoming(),actor,'short',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_REQUEST_INVALID'});
  for(const value of [
    '{"id":"shift-1","expectedVersion":3,"amountMinor":50000}',
    '{"id":"shift-1","expectedVersion":3,"amountMinor":0,"reason":"Opening float"}',
    '{"id":"shift-1","expectedVersion":0,"amountMinor":50000,"reason":"Opening float"}',
    '{"id":"shift-1","expectedVersion":3,"amountMinor":50000,"reason":"a"}',
    '{"id":"shift-1","expectedVersion":3,"amountMinor":50000,"reason":"Opening float","extra":1}',
    '[]',
  ])
    await expect(client({data:receipt,context})
      .cash(incoming(),actor,'cash-command-0001',value))
      .rejects.toMatchObject({code:'NATIVE_POS_CASH_REQUEST_INVALID'});
  const noPermission={...actor,iam:{permissions:[]}};
  await expect(client({data:receipt,context})
    .cash(incoming(),noPermission,'cash-command-0001',body))
    .rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
  const noModule={...actor,modules:[]};
  await expect(client({data:receipt,context})
    .cash(incoming(),noModule,'cash-command-0001',body))
    .rejects.toMatchObject({code:'POS_MODULE_FORBIDDEN',status:403});
  const department={...actor,departmentId:'department'};
  await expect(client({data:receipt,context})
    .cash(incoming(),department,'cash-command-0001',body))
    .rejects.toMatchObject({code:'POS_BRANCH_REQUIRED',status:403});
  const noAuthority={...actor,authority:undefined};
  await expect(client({data:receipt,context})
    .cash(incoming(),noAuthority,'cash-command-0001',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_REQUEST_INVALID'});
 });

 it('rejects a Host or origin that is not the configured exact authority',async()=>{
  const client=createNativePosCashClient(
    nativePosCashConfiguration(config()),
    vi.fn().mockRejectedValue(new Error('offline')),
  );
  await expect(client.cash(incoming({host:'evil.example.com'}),actor,'cash-command-0001',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_AUTHORITY_INVALID'});
  await expect(client.cash(incoming({origin:'https://evil.example.com'}),actor,'cash-command-0001',body))
    .rejects.toMatchObject({code:'ORIGIN_FORBIDDEN'});
  const wrongHolding={...actor,holdingId:'h002'};
  await expect(client.cash(incoming(),wrongHolding,'cash-command-0001',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_AUTHORITY_INVALID'});
  await expect(client.cash(incoming(),actor,'cash-command-0001',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_UNAVAILABLE'});
  const oversized={...incoming(),get:(name:string)=>name==='cookie'?'x'.repeat(8193):incoming().get(name)};
  await expect(client.cash(oversized,actor,'cash-command-0001',body))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_COOKIE_LIMIT'});
 });

 it('fails closed when the native POS cash configuration is absent',()=>{
  const previous=process.env.ERPX_NATIVE_POS_CASH_CONFIG;
  delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;
  expect(nativePosCashAvailable()).toBe(false);
  if(previous!==undefined)process.env.ERPX_NATIVE_POS_CASH_CONFIG=previous;
  process.env.ERPX_NATIVE_POS_CASH_CONFIG='{}';
  expect(nativePosCashAvailable()).toBe(true);
  delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;
 });

 it('rejects reserved loopback ports, insecure Holding origins and malformed configuration',()=>{
  for(const base of [
    'http://127.0.0.1:3100','http://127.0.0.1:3101','http://127.0.0.1:3103',
    'http://127.0.0.1:3000','http://127.0.0.1:8080','http://10.0.0.1:44994',
    'http://127.0.0.1:44994/path',
  ])
    expect(()=>createNativePosCashClient(nativePosCashConfiguration(config({privateBaseUrl:base})),vi.fn())).toThrow();
  expect(()=>createNativePosCashClient(nativePosCashConfiguration(config({
    holdings:[{origin:'http://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  })),vi.fn())).toThrow();
  expect(()=>createNativePosCashClient(nativePosCashConfiguration(config({
    holdings:[
      {origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'},
      {origin:'https://north.example.com',holdingSlug:'acme',holdingId:'h002'},
    ],
  })),vi.fn())).toThrow();
  expect(()=>nativePosCashConfiguration('{not-json')).toThrow();
  expect(()=>nativePosCashConfiguration(config({timeoutMs:249}))).not.toThrow();
  expect(()=>createNativePosCashClient(nativePosCashConfiguration(config({timeoutMs:249})),vi.fn())).toThrow();
 });

 it('maps transport failures to the retained POS route status policy',async()=>{
  const {nativePosCashFailure}=await import('../../../modules/pos/ui/src/adapters/server/native-pos-cash');
  expect(nativePosCashFailure(new NativePosCashError('NATIVE_POS_CASH_CONTEXT_CHANGED')))
    .toMatchObject({status:409,code:'WORK_CONTEXT_CHANGED'});
  expect(nativePosCashFailure(new NativePosCashError('NATIVE_POS_CASH_REQUEST_INVALID')))
    .toMatchObject({status:422,code:'POS_CASH_REQUEST_INVALID'});
  expect(nativePosCashFailure(new NativePosCashError('NATIVE_POS_CASH_AUTHORITY_INVALID')))
    .toMatchObject({status:503,code:'NATIVE_POS_CASH_UNAVAILABLE'});
  expect(nativePosCashFailure(new NativePosCashError('NATIVE_POS_CASH_CONFIGURATION_INVALID')))
    .toMatchObject({status:503,code:'NATIVE_POS_CASH_UNAVAILABLE'});
  expect(nativePosCashFailure(new NativePosCashError('POS_VERSION_CONFLICT',409,'Changed.')))
    .toMatchObject({status:409,code:'POS_VERSION_CONFLICT'});
  expect(nativePosCashFailure(new Error('other'))).toBeUndefined();
 });

 it('forwards a native POS command to its documented owner endpoint',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({
    data:{id:'0f8fad5b-d9cb-469f-a165-70867728950e',version:2},
    context,
  }));
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
  const commandBody=JSON.stringify({id:'0f8fad5b-d9cb-469f-a165-70867728950e',expectedVersion:1,attachmentSetIds:[]});
  const result=await client.command(incoming(),actor,'sale.cancel','pos-command-0002',commandBody);
  expect(result).toEqual({id:'0f8fad5b-d9cb-469f-a165-70867728950e',version:2});
  const [method,url,headers,sent]=transport.mock.calls[0];
  expect(method).toBe('POST');
  expect(url.toString()).toBe('http://127.0.0.1:44994/api/v1/holdings/acme/pos/commands/sale.cancel');
  expect(headers.get('idempotency-key')).toBe('pos-command-0002');
  expect(headers.get('x-erpx-workspace-branch')).toBe('north');
  expect(JSON.parse(sent)).toEqual(JSON.parse(commandBody));
 });

 it('selects the native command permission and rejects unsupported operations and malformed acknowledgements',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({
    data:{id:'shift'},context,
  }));
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
  await expect(client.command(incoming(),actor,'shift.review','pos-command-0003','{}'))
    .rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
  const reviewer={...actor,iam:{permissions:['pos.approve']}};
  const reviewerClient=createNativePosCashClient(
    nativePosCashConfiguration(config()),
    vi.fn().mockResolvedValue(ok({
      data:{id:'shift',version:2},
      context:{...context,permissions:['pos.approve']},
    })),
  );
  await expect(reviewerClient.command(incoming(),reviewer,'shift.review','pos-command-0003','{"id":"shift","expectedVersion":1,"reason":"Review"}'))
    .resolves.toEqual({id:'shift',version:2});
  await expect(client.command(incoming(),actor,'payment.retry','pos-command-0003','{}'))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
  await expect(client.command(incoming(),actor,'settings.operations','pos-command-0003','{"expectedVersion":1,"enabled":true,"cashierDiscountBps":0}'))
    .rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
  await expect(client.command(incoming(),actor,'table.create','pos-command-0003','{"registerId":"register","name":"Table","seats":2}'))
    .rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
  await expect(client.command(incoming(),actor,'sale.approve_discount','pos-command-0003','{"id":"sale","expectedVersion":1,"reason":"Approved"}'))
    .rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
  await expect(client.command(incoming(),actor,'sale.cancel','pos-command-0003','{"id":"sale","expectedVersion":1}'))
    .rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
  expect(transport).toHaveBeenCalledTimes(2);
 });

 it('maps the closed native command set to retained package scopes',async()=>{
  const {NATIVE_POS_COMMANDS,nativePosCommandAvailable,nativePosCommandCapability,nativePosCommandScope,nativePosWorkflowOperation} =
    await import('../../../modules/pos/ui/src/adapters/server/native-pos-cash');
  expect([...NATIVE_POS_COMMANDS]).toEqual([
    'connection.create','connection.refresh','payment.retry','payment.cancel',
    'kitchen.send','kitchen.start','kitchen.ready','kitchen.deliver','kitchen.cancel',
    'shift.open','shift.close','shift.review','cash.approve',
    'sale.create','sale.add','sale.update_line','sale.customer','sale.guests','sale.move_table','sale.remove',
    'sale.discount','sale.merge','sale.split','payment.create','payment.verify_transfer','payment.cancel_transfer','sale.complete','sale.hold','sale.resume','sale.cancel','sale.approve_discount',
    'refund.request','refund.approve','refund.reject',
    'settings.operations','settings.schedules','settings.service_policy','accounting.approve','table.create',
    'settings.save','accounting.prepare','register.save','catalog.save',
    'settlement.refresh','settlement.map_external','settlement.match',
    'exception.attach_provider','exception.retry',
    'sale.charge_to_room','room_charge_reversal.request','room_charge_reversal.approve_pos','room_charge_reversal.reject_pos',
  ]);
  expect(nativePosCommandCapability('shift.open')).toEqual({capability:'pos.shifts',purpose:'new-work'});
  expect(nativePosCommandCapability('shift.close')).toEqual({capability:'pos.shifts',purpose:'settle-existing'});
  expect(nativePosCommandCapability('cash.approve')).toEqual({capability:'pos.shifts',purpose:'settle-existing'});
  expect(nativePosCommandCapability('sale.create')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosCommandCapability('sale.add')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosCommandCapability('sale.update_line')).toEqual({capability:'pos.sales',purpose:'new-work'});
  for (const operation of ['sale.customer','sale.guests','sale.move_table','sale.remove','sale.discount','sale.merge','sale.split'])
    expect(nativePosCommandCapability(operation)).toEqual({capability:'pos.sales',purpose:'new-work'});
  for(const operation of ['kitchen.start','kitchen.ready','kitchen.deliver','kitchen.cancel'])expect(nativePosCommandCapability(operation)).toEqual({capability:'pos.sales',purpose:'settle-existing'});
  expect(nativePosCommandCapability('kitchen.send')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosCommandCapability('sale.cancel')).toEqual({capability:'pos.sales',purpose:'settle-existing'});
  expect(nativePosCommandCapability('refund.request')).toEqual({capability:'pos.refunds',purpose:'settle-existing'});
  expect(nativePosCommandCapability('refund.approve')).toEqual({capability:'pos.refunds',purpose:'settle-existing'});
  expect(nativePosCommandCapability('payment.create')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosCommandCapability('payment.verify_transfer')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosCommandCapability('payment.cancel_transfer')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosCommandCapability('sale.complete')).toEqual({capability:'pos.sales',purpose:'settle-existing'});
  expect(nativePosCommandCapability('sale.approve_discount')).toEqual({capability:'pos.sales',purpose:'settle-existing'});
  expect(nativePosCommandCapability('settings.operations')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosCommandCapability('accounting.approve')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosCommandCapability('table.create')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosWorkflowOperation('payment.create')).toBe(true);
  expect(nativePosWorkflowOperation('refund.approve')).toBe(true);
  expect(nativePosWorkflowOperation('connection.oauth')).toBe(false);
  expect(nativePosWorkflowOperation('settings.save')).toBe(true);
  expect(nativePosWorkflowOperation('settings.service_policy')).toBe(true);
  expect(nativePosWorkflowOperation('sale.guests')).toBe(true);
  expect(nativePosCommandCapability('settings.service_policy')).toEqual({capability:'pos.sales',purpose:'new-work'});
  for(const operation of ['settlement.refresh','settlement.map_external','settlement.match','exception.attach_provider','exception.retry','sale.charge_to_room','room_charge_reversal.approve_pos','room_charge_reversal.reject_pos'])
    expect(nativePosCommandCapability(operation)).toEqual({capability:'pos.sales',purpose:'settle-existing'});
  expect(nativePosCommandCapability('room_charge_reversal.request')).toEqual({capability:'pos.sales',purpose:'new-work'});
  expect(nativePosCommandCapability('sale.reverse_room_charge')).toBeUndefined();
  expect(nativePosCommandCapability('room_charge_reversal.approve_pms')).toBeUndefined();
  const previous=process.env.ERPX_NATIVE_POS_CASH_CONFIG;
  delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;
  expect(nativePosCommandAvailable()).toBe(false);
  expect(nativePosCommandScope('shift.open')).toBeUndefined();
  process.env.ERPX_NATIVE_POS_CASH_CONFIG=config();
  expect(nativePosCommandScope('shift.open')).toEqual({capability:'pos.shifts',purpose:'new-work'});
  expect(nativePosCommandScope('payment.retry')).toEqual({capability:'pos.sales',purpose:'settle-existing'});
  if(previous!==undefined)process.env.ERPX_NATIVE_POS_CASH_CONFIG=previous;
  else delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;
 });
});

describe('native POS workspace cutover boundary',()=>{
 const previous=process.env.ERPX_NATIVE_POS_CASH_CONFIG;
 let server:NativeTransport;
 beforeEach(async()=>{server=await startNativeTransport();});
 afterEach(async()=>{
  await server.close();
  if(previous===undefined)delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;
  else process.env.ERPX_NATIVE_POS_CASH_CONFIG=previous;
 });

 it('forwards cursor and finance workspace queries to the native transport',async()=>{
  process.env.ERPX_NATIVE_POS_CASH_CONFIG=JSON.stringify({privateBaseUrl:server.baseUrl,timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]});
  const responseContext={userId:'user',holdingId:'h001',companyId:'company',assignmentId:'assignment',revision:7,assignmentVersion:3};
  server.enqueueJson({data:{sales:[]},context:responseContext});
  await expect(nativePosWorkspace(actor as never,incoming(),new URLSearchParams('tab=history&cursor=next'))).resolves.toEqual({sales:[]});
  expect(server.requests[0]!.url).toContain('cursor=next');
  server.enqueueJson({data:{sales:[]},context:responseContext});
  await expect(nativePosWorkspace(actor as never,incoming(),new URLSearchParams('tab=sale&finance=1'))).resolves.toEqual({sales:[]});
  expect(server.requests[1]!.url).toContain('finance=1');
 });

 it('returns undefined for the retained fallback when the transport is unconfigured, even with cursor or finance',async()=>{
  delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;
  await expect(nativePosWorkspace(actor as never,incoming(),new URLSearchParams('tab=history&cursor=next'))).resolves.toBeUndefined();
  await expect(nativePosWorkspace(actor as never,incoming(),new URLSearchParams('tab=reports&finance=1'))).resolves.toBeUndefined();
  expect(server.requests).toHaveLength(0);
 });
});

it('native setup commands preserve grouped menu JSON and the accounting prepare permission',async()=>{
 const configure={...actor,iam:{permissions:['pos.configure']}},preparer={...actor,branchId:null,assignmentScope:'holding',scope:{kind:'holding'},iam:{permissions:['pos.accounting.prepare']}} as NativePosCashActor;
 const grouped=JSON.stringify({productId:'product',kind:'service',modifiers:{version:2,groups:[{id:'base',name:'Base',minSelections:1,maxSelections:1,choices:[{id:'rice',name:'Rice',priceMinor:0}]}]},expectedVersion:0});
 const transport=vi.fn().mockResolvedValue(ok({data:{id:'product',version:1},context:{...context,permissions:['pos.configure']}}));
 const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
 await expect(client.command(incoming(),configure,'catalog.save','catalog-command-0001',grouped)).resolves.toEqual({id:'product',version:1});
 expect(transport.mock.calls[0][1].pathname).toBe('/api/v1/holdings/acme/pos/commands/catalog.save');expect(transport.mock.calls[0][3]).toBe(grouped);
 await expect(client.command(incoming(),actor,'catalog.save','catalog-command-0002',grouped)).rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
 await expect(client.command(incoming(),configure,'settings.save','settings-command-0001','{}')).rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
 const prepared=createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn().mockResolvedValue(ok({data:{id:'company',version:1,state:'prepared'},context:{...context,branchId:null,branchSlug:null,assignmentScopeKind:'holding',permissions:['pos.accounting.prepare']}})));
 await expect(prepared.command(incoming(),preparer,'settings.save','settings-command-0002','{"expectedVersion":0}')).resolves.toEqual({id:'company',version:1,state:'prepared'});
});

it('preserves captured cashier and accounting acknowledgements across exact native retries',async()=>{
 const paymentId='0f8fad5b-d9cb-469f-a165-70867728950e';
 const cases:[string,Record<string,unknown>,Record<string,unknown>,string][]=[
  ['payment.create',{id:'sale',expectedVersion:1},{id:paymentId,version:2,saleId:'sale'},'pos.sell'],
  ['sale.complete',{id:'sale',expectedVersion:2},{id:'sale',version:3,state:'completed',invoiceId:'actual-invoice'},'pos.sell'],
  ['payment.verify_transfer',{id:paymentId,expectedVersion:1,bankTransactionId:'bank-evidence'},{id:paymentId,version:2,saleId:'sale',state:'succeeded',bankTransactionId:'bank-evidence'},'finance.approve'],
  ['payment.cancel_transfer',{id:paymentId,expectedVersion:1},{id:paymentId,version:2,saleId:'sale',state:'cancelled'},'pos.sell'],
  ['accounting.approve',{expectedVersion:1},{id:'company',version:2,state:'approved'},'pos.accounting.approve'],
  ['accounting.prepare',{expectedVersion:0},{id:'company',version:1,state:'prepared'},'pos.accounting.prepare'],
  ['settings.service_policy',{expectedVersion:3,policy:{enabled:false}},{id:'company',version:4,state:'prepared'},'pos.accounting.prepare'],
  ['sale.guests',{id:'sale',expectedVersion:2,guests:6},{id:'sale',version:3},'pos.sell'],
 ];
 for(const [op,input,data,permission] of cases){
  const company=op.startsWith('accounting.')||op==='settings.service_policy';const a={...actor,...(company?{branchId:null,assignmentScope:'holding',scope:{kind:'holding'} as const}:{}),iam:{permissions:[permission]}};
  const responseContext={...context,...(company?{branchId:null,branchSlug:null,assignmentScopeKind:'holding'}:{}),permissions:[permission]};
  const transport=vi.fn(async()=>ok({data,context:responseContext}));const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
  const bytes=JSON.stringify(input),key='exact-ack-command-0001';
  expect(await client.command(incoming(),a,op,key,bytes)).toEqual(data);
  expect(await client.command(incoming(),a,op,key,bytes)).toEqual(data);
  expect(transport.mock.calls).toHaveLength(2);
 }
});

it('refuses incomplete, mixed or mismatched native cashier receipts without inventing success fields',async()=>{
 const id='0f8fad5b-d9cb-469f-a165-70867728950e';
 const cases:[string,Record<string,unknown>,Record<string,unknown>][]=[
  ['payment.create',{id:'sale',expectedVersion:1},{id,version:2}],
  ['payment.create',{id:'sale',expectedVersion:1},{id,version:2,saleId:'other'}],
  ['sale.complete',{id:'sale',expectedVersion:2},{id:'sale',version:3}],
  ['sale.complete',{id:'sale',expectedVersion:2},{id:'sale',version:3,state:'completed'}],
  ['sale.complete',{id:'sale',expectedVersion:2},{id:'sale',version:3,state:'completed',invoiceId:null,saleId:'sale'}],
  ['payment.cancel_transfer',{id,expectedVersion:1},{id,version:2,state:'cancelled'}],
 ];
 for(const [op,input,data] of cases){const client=createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn(async()=>ok({data,context})));await expect(client.command(incoming(),actor,op,'invalid-ack-command-0001',JSON.stringify(input))).rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});}
});

it('requires the exact accounting and Finance approval duties before transport',async()=>{
 const transport=vi.fn();const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
 const seller={...actor,iam:{permissions:['pos.sell','pos.approve']}};
 for(const op of ['accounting.approve','payment.verify_transfer'])await expect(client.command(incoming(),seller,op,'forbidden-ack-command-0001','{"id":"sale","expectedVersion":1}')).rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
 expect(transport).not.toHaveBeenCalled();
});

it('policy transport requires preparation duty and refuses wrong prepared or guest acknowledgements',async()=>{
 const preparer={...actor,branchId:null,assignmentScope:'holding',scope:{kind:'holding'},iam:{permissions:['pos.accounting.prepare']}} as NativePosCashActor;
 const preparedContext={...context,branchId:null,branchSlug:null,assignmentScopeKind:'holding',permissions:['pos.accounting.prepare']};
 const denied=vi.fn();await expect(createNativePosCashClient(nativePosCashConfiguration(config()),denied).command(incoming(),actor,'settings.service_policy','policy-permission-0001','{"expectedVersion":3}')).rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});expect(denied).not.toHaveBeenCalled();
 const policyBody=JSON.stringify({expectedVersion:3,policy:{version:1,enabled:false}});
 for(const data of [{id:'company',version:4},{id:'company',version:4,state:'approved'},{id:'foreign',version:4,state:'prepared'},{id:'company',version:5,state:'prepared'},{id:'company',version:4,state:'prepared',accountId:'private'}]){
  const transport=vi.fn<NativePosCashTransport>(async()=>ok({data,context:preparedContext}));await expect(createNativePosCashClient(nativePosCashConfiguration(config()),transport).command(incoming(),preparer,'settings.service_policy','policy-shape-0001',policyBody)).rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});expect(transport.mock.calls[0][3]).toBe(policyBody);
 }
 for(const data of [{id:'sale'},{id:'foreign',version:3},{id:'sale',version:4},{id:'sale',version:3,state:'prepared'}]){
  await expect(createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn(async()=>ok({data,context}))).command(incoming(),actor,'sale.guests','guest-shape-0001','{"id":"sale","expectedVersion":2,"guests":6}')).rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
 }
});

it('kitchen native commands preserve exact bytes and captured fulfillment state/version',async()=>{
 const states:Record<string,string>={'kitchen.send':'queued','kitchen.start':'preparing','kitchen.ready':'ready','kitchen.deliver':'delivered','kitchen.cancel':'cancelled'};
 for(const [op,state] of Object.entries(states)){
  const permissions=op==='kitchen.cancel'?['pos.kitchen','pos.approve']:['kitchen.start','kitchen.ready'].includes(op)?['pos.kitchen']:['pos.sell'];
  const a={...actor,iam:{permissions}},ctx={...context,permissions};
  const body='{"id":"food","expectedVersion":3,"reason":"Customer cancelled"}',data={id:'food',version:4,state};
  const transport=vi.fn<NativePosCashTransport>(async()=>ok({data,context:ctx}));
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
  expect(await client.command(incoming(),a,op,'kitchen-exact-key',body)).toEqual(data);
  expect(await client.command(incoming(),a,op,'kitchen-exact-key',body)).toEqual(data);
  expect(transport.mock.calls.every(call=>call[3]===body)).toBe(true);
  expect(transport.mock.calls[0][1].pathname).toBe(`/api/v1/holdings/acme/pos/commands/${op}`);
  for(const malformed of [{id:'food',state},{id:'food',version:4},{id:'food',version:5,state},{id:'other',version:4,state},{id:'food',version:4,state:'completed'},{...data,accounts_json:'private'}]){
   const bad=createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn(async()=>ok({data:malformed,context:ctx})));
   await expect(bad.command(incoming(),a,op,'kitchen-bad-key',body)).rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
  }
 }
});

it('requires both actual kitchen and approval duties for cancellation before transport',async()=>{
 const transport=vi.fn(),client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
 for(const permissions of [['pos.sell'],['pos.approve'],['pos.kitchen']]){
  await expect(client.command(incoming(),{...actor,iam:{permissions}},'kitchen.cancel','kitchen-role-key','{"id":"food","expectedVersion":1,"reason":"Cancel food"}')).rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
 }
 expect(transport).not.toHaveBeenCalled();
});


it('requires exact queued provider acknowledgements and current Company configuration duties',async()=>{
 const companyActor={...actor,branchId:null,scope:{kind:'holding'} as const,assignmentScope:'holding',iam:{permissions:['finance.approve']}};
 const companyContext={...context,branchId:null,branchSlug:null,assignmentScopeKind:'holding',permissions:['finance.approve']};
 for(const operation of ['connection.create','connection.refresh']) {
  const data={...receipt,queued:true,operation};
  const transport=vi.fn().mockResolvedValue(ok({data,context:companyContext}));
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
  expect(await client.command(incoming(),companyActor,operation,'provider-connect-001','{"livemode":false}')).toEqual(data);
  for(const bad of [{...receipt},{...data,queued:false},{...data,operation:'payment.cancel'},{...data,url:'https://evil.example'}]) {
   const malformed=createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn().mockResolvedValue(ok({data:bad,context:companyContext})));
   await expect(malformed.command(incoming(),companyActor,operation,'provider-connect-001','{"livemode":false}')).rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
  }
  await expect(client.command(incoming(),{...actor,iam:{permissions:['finance.approve']}},operation,'provider-connect-001','{}')).rejects.toMatchObject({code:'POS_COMPANY_SETTINGS'});
 }
 for(const operation of ['payment.retry','payment.cancel']) {
  const data={id:'payment',version:5,queued:true,operation};
  const raw='{"id":"payment","expectedVersion":4}';
  const transport=vi.fn().mockResolvedValue(ok({data,context}));
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
  expect(await client.command(incoming(),actor,operation,'provider-payment-001',raw)).toEqual(data);
  expect(transport.mock.calls[0][3]).toBe(raw);
  for(const bad of [{...data,version:4},{...data,id:'other'},{...data,queued:false},{...data,paid:true}]) {
   const malformed=createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn().mockResolvedValue(ok({data:bad,context})));
   await expect(malformed.command(incoming(),actor,operation,'provider-payment-001',raw)).rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
  }
 }
});

it('routes Company-area settlement and exception commands only with Finance approval duties',async()=>{
 const companyActor={...actor,branchId:null,scope:{kind:'holding'} as const,assignmentScope:'holding',iam:{permissions:['finance.approve']}};
 const companyContext={...context,branchId:null,branchSlug:null,assignmentScopeKind:'holding',permissions:['finance.approve']};
 const cases:[string,Record<string,unknown>,Record<string,unknown>][]=[
  ['settlement.refresh',{expectedVersion:3,accountingDate:'2026-12-14',reason:'Sync balance'},{...receipt,queued:true,operation:'settlement.refresh'}],
  ['settlement.map_external',{id:'settlement-1',expectedVersion:2,journalId:'journal-1',reason:'Map manual journal'},{id:'settlement-1'}],
  ['settlement.match',{id:'settlement-1',expectedVersion:2,bankTransactionId:'bank-1',bankVersion:4,reason:'Confirm payout bank'},{id:'settlement-1'}],
  ['exception.attach_provider',{id:'job-1',providerId:'cs_test123',accountingDate:'2026-12-14',reason:'Bind checkout'},{id:'job-1'}],
  ['exception.retry',{id:'job-1',accountingDate:'2026-12-14',reason:'Retry provider check'},{id:'job-1'}],
 ];
 for(const [operation,input,data] of cases){
  const transport=vi.fn().mockResolvedValue(ok({data,context:companyContext}));
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),transport);
  const raw=JSON.stringify(input);
  expect(await client.command(incoming(),companyActor,operation,'settlement-exception-01',raw)).toEqual(data);
  expect(transport.mock.calls[0][1].pathname).toBe(`/api/v1/holdings/acme/pos/commands/${operation}`);
  expect(transport.mock.calls[0][3]).toBe(raw);
 }
 const denied=vi.fn();
 const deniedClient=createNativePosCashClient(nativePosCashConfiguration(config()),denied);
 await expect(deniedClient.command(incoming(),{...companyActor,iam:{permissions:['pos.sell']}},'settlement.match','settlement-exception-01','{"id":"settlement-1","expectedVersion":2,"bankTransactionId":"bank-1","bankVersion":4,"reason":"Confirm payout bank"}')).rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
 await expect(deniedClient.command(incoming(),{...companyActor,iam:{permissions:['pos.sell']}},'exception.retry','settlement-exception-01','{"id":"job-1","accountingDate":"2026-12-14","reason":"Retry provider check"}')).rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
 expect(denied).not.toHaveBeenCalled();
 const branchFinance={...actor,iam:{permissions:['finance.approve']}};
 for(const operation of ['settlement.refresh','settlement.map_external','settlement.match','exception.attach_provider','exception.retry'])
  await expect(deniedClient.command(incoming(),branchFinance,operation,'settlement-exception-01','{}')).rejects.toMatchObject({code:'POS_COMPANY_SETTINGS',status:403});
 expect(denied).not.toHaveBeenCalled();
 const approver={...companyActor,iam:{permissions:['pos.approve']}};
 const approverContext={...companyContext,permissions:['pos.approve']};
 const retryTransport=vi.fn().mockResolvedValue(ok({data:{id:'job-1'},context:approverContext}));
 await expect(createNativePosCashClient(nativePosCashConfiguration(config()),retryTransport).command(incoming(),approver,'exception.retry','settlement-exception-01','{"id":"job-1","accountingDate":"2026-12-14","reason":"Retry provider check"}')).resolves.toEqual({id:'job-1'});
});

it('refuses mismatched settlement and exception acknowledgements',async()=>{
 const companyActor={...actor,branchId:null,scope:{kind:'holding'} as const,assignmentScope:'holding',iam:{permissions:['finance.approve']}};
 const companyContext={...context,branchId:null,branchSlug:null,assignmentScopeKind:'holding',permissions:['finance.approve']};
 const cases:[string,Record<string,unknown>,Record<string,unknown>][]=[
  ['settlement.refresh',{expectedVersion:3,accountingDate:'2026-12-14',reason:'Sync balance'},{id:'not-a-uuid',queued:true,operation:'settlement.refresh'}],
  ['settlement.refresh',{expectedVersion:3,accountingDate:'2026-12-14',reason:'Sync balance'},{...receipt,operation:'connection.create'}],
  ['settlement.refresh',{expectedVersion:3,accountingDate:'2026-12-14',reason:'Sync balance'},{...receipt,queued:true,operation:'settlement.refresh',version:4}],
  ['settlement.map_external',{id:'settlement-1',expectedVersion:2,journalId:'journal-1',reason:'Map manual journal'},{id:'settlement-2'}],
  ['settlement.match',{id:'settlement-1',expectedVersion:2,bankTransactionId:'bank-1',bankVersion:4,reason:'Confirm payout bank'},{id:'settlement-1',version:3}],
  ['exception.attach_provider',{id:'job-1',providerId:'cs_test123',accountingDate:'2026-12-14',reason:'Bind checkout'},{id:'job-2'}],
  ['exception.retry',{id:'job-1',accountingDate:'2026-12-14',reason:'Retry provider check'},{id:'job-1',queued:true,operation:'exception.retry'}],
 ];
 for(const [operation,input,data] of cases){
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn(async()=>ok({data,context:companyContext})));
  await expect(client.command(incoming(),companyActor,operation,'settlement-exception-02',JSON.stringify(input))).rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
 }
});

it('routes POS room-charge commands with exact sale, property and review acknowledgements',async()=>{
 const chargedInput={id:'sale-1',expectedVersion:2,propertyId:'property-1',stayId:'stay-1',expectedPropertyVersion:5};
 const charged={id:'sale-1',state:'completed',tender:'room_charge',propertyId:'property-1',stayId:'stay-1',guestAccountEntryId:'entry-1'};
 const chargeTransport=vi.fn().mockResolvedValue(ok({data:charged,context}));
 const chargeClient=createNativePosCashClient(nativePosCashConfiguration(config()),chargeTransport);
 expect(await chargeClient.command(incoming(),actor,'sale.charge_to_room','room-charge-command-01',JSON.stringify(chargedInput))).toEqual(charged);
 expect(chargeTransport.mock.calls[0][1].pathname).toBe('/api/v1/holdings/acme/pos/commands/sale.charge_to_room');
 const requestInput={id:'sale-1',expectedVersion:3,propertyId:'property-1',expectedPropertyVersion:5,reason:'Guest dispute',restockLineIds:[]};
 const requested={id:receipt.id,version:1,saleId:'sale-1',state:'requested'};
 const requestClient=createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn(async()=>ok({data:requested,context})));
 expect(await requestClient.command(incoming(),actor,'room_charge_reversal.request','room-charge-command-02',JSON.stringify(requestInput))).toEqual(requested);
 const approver={...actor,iam:{permissions:['pos.approve']}};
 const approverContext={...context,permissions:['pos.approve']};
 const reviewInput={id:'reversal-1',expectedVersion:1,reason:'Verified on bill'};
 for(const [operation,data] of [['room_charge_reversal.approve_pos',{id:'reversal-1',version:2,saleId:'sale-1',state:'pos_approved'}],['room_charge_reversal.reject_pos',{id:'reversal-1',version:2,saleId:'sale-1',state:'rejected'}]] as [string,Record<string,unknown>][]){
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn(async()=>ok({data,context:approverContext})));
  expect(await client.command(incoming(),approver,operation,'room-charge-command-03',JSON.stringify(reviewInput))).toEqual(data);
 }
 const denied=vi.fn();
 const deniedClient=createNativePosCashClient(nativePosCashConfiguration(config()),denied);
 await expect(deniedClient.command(incoming(),actor,'room_charge_reversal.approve_pos','room-charge-command-04',JSON.stringify(reviewInput))).rejects.toMatchObject({code:'POS_PERMISSION_REQUIRED',status:403});
 await expect(deniedClient.command(incoming(),actor,'sale.reverse_room_charge','room-charge-command-04',JSON.stringify(chargedInput))).rejects.toMatchObject({code:'NATIVE_POS_CASH_REQUEST_INVALID'});
 await expect(deniedClient.command(incoming(),actor,'room_charge_reversal.approve_pms','room-charge-command-04',JSON.stringify(reviewInput))).rejects.toMatchObject({code:'NATIVE_POS_CASH_REQUEST_INVALID'});
 expect(denied).not.toHaveBeenCalled();
 const badCases:[string,Record<string,unknown>,Record<string,unknown>,NativePosCashActor,unknown][]=[
  ['sale.charge_to_room',chargedInput,{...charged,propertyId:'other-property'},actor,context],
  ['sale.charge_to_room',chargedInput,{...charged,state:'open'},actor,context],
  ['sale.charge_to_room',chargedInput,{...charged,version:3},actor,context],
  ['room_charge_reversal.request',requestInput,{...requested,version:2},actor,context],
  ['room_charge_reversal.request',requestInput,{...requested,id:'not-a-workspace-uuid'},actor,context],
  ['room_charge_reversal.request',requestInput,{...requested,saleId:'sale-2'},actor,context],
  ['room_charge_reversal.approve_pos',reviewInput,{id:'reversal-1',version:2,saleId:'sale-1',state:'rejected'},approver,approverContext],
  ['room_charge_reversal.reject_pos',reviewInput,{id:'reversal-1',version:3,saleId:'sale-1',state:'rejected'},approver,approverContext],
 ];
 for(const [operation,input,data,a,ctx] of badCases){
  const client=createNativePosCashClient(nativePosCashConfiguration(config()),vi.fn(async()=>ok({data,context:ctx})));
  const key=operation==='sale.charge_to_room'?'room-charge-command-05':'room-charge-command-06';
  await expect(client.command(incoming(),a,operation,key,JSON.stringify(input))).rejects.toMatchObject({code:'NATIVE_POS_CASH_RESPONSE_INVALID'});
 }
});
