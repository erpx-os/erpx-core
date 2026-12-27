import {describe,it,expect,vi} from 'vitest';
vi.mock('server-only',()=>({}));
vi.mock('@erpx/identity-access-server/public/authorization',()=>({currentSession:async()=>({requestHeaders:new Headers({host:'acme.example.com',cookie:'__Host-erpx-product=session'})})}));
import {
  createNativeCustomerAccessClient,
  nativeCustomerAccessAvailable,
  nativeCustomerAccessConfiguration,
  NativeCustomerAccessError,
  type NativeCustomerAccessPageContext,
} from '../../../modules/sales/ui/src/public/native-customer-access';
import { nativeCustomerAccessDetailHistory, nativeCustomerAccessFailure, nativeCustomerAccessWorkspace } from '../../../modules/sales/ui/src/public/native-customer-access-page';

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
const actor:NativeCustomerAccessPageContext={
  userId:'user',holdingId:'h001',holdingSlug:'acme',companyId:'company',
  branchId:null,departmentId:null,assignmentId:'assignment',role:'owner',
  assignmentScope:'holding',scope:{kind:'holding'},authority:{revision:7,assignmentVersion:3},
  modules:['sales'],iam:{permissions:['commerce.read','commerce.sales','commerce.approve']},
};
const context={userId:'user',holdingId:'h001',companyId:'company',branchId:null,
  departmentId:null,branchSlug:null,departmentSlug:null,assignmentId:'assignment',
  assignmentVersion:3,revision:7,role:'owner',assignmentScopeKind:'holding',
  modules:['sales'],permissions:['commerce.read','commerce.sales','commerce.approve'],
  expiresAt:9_007_199_254_740_991};
const row={id:'customer-access-review-1',company_id:'company',order_id:'order-1',
  customer_id:'customer-1',email:'customer@example.test',expires_at:1_800_086_400_000,
  status:'pending',reason:'Verified source-bound customer authority',created_by:'requester',
  approved_by:null,reviewed_at:null,version:1,created_at:1_799_999_999_000,
  updated_at:1_799_999_999_000,number:'QT-100',order_state:'confirmed',branch_id:null,
  department_id:null,reviewers:1,canReview:true,canReject:true,canRevoke:true,canInvite:false};
const source={id:'order-1',number:'QT-100',name:'Synthetic Customer',version:3};
const event={version:1,action:'request',actor_id:'requester',
  reason:'Verified source-bound customer authority',created_at:1_799_999_999_000};
const read={binding_version:1,user_id:'portal-user',read_at:1_799_999_998_000,
  projection_version:'v1'};
const detailData={binding:row,events:[event],reads:[read],invitations:[],invitationEvents:[]};
const input={holdingSlug:'acme',expected:{companyId:'company',assignmentId:'assignment',revision:7,assignmentVersion:3}};
const ok=(value:unknown)=>new Response(JSON.stringify(value),{status:200,headers:{'content-type':'application/json'}});

describe('native Customer Authority customer-access transport',()=>{
 it('accepts one bounded contributor Holding port and prefers the forwarded host',async()=>{
  const contributor={...JSON.parse(config()),holdings:[{origin:'https://acme.example.com:3443',holdingSlug:'acme',holdingId:'h001'}]};
  const transport=vi.fn().mockResolvedValue(ok({data:{rows:[row],sources:[source]},context}));
  const access=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(JSON.stringify(contributor)),transport);
  await access.workspace(incoming({host:'127.0.0.1:3206','x-forwarded-host':'acme.example.com:3443'}),actor,input);
  expect(transport.mock.calls[0][1].get('host')).toBe('acme.example.com:3443');
  for(const origin of ['https://acme.example.com:0','https://acme.example.com:65536','https://acme.example.com:abc'])
    expect(()=>createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config({holdings:[{origin,holdingSlug:'acme',holdingId:'h001'}]})),vi.fn())).toThrow();
 });

 it('forwards the exact workspace Host, session and context CAS',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:{rows:[row],sources:[source]},context}));
  const access=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),transport);
  const result=await access.workspace(incoming(),actor,input);
  expect(result.rows).toEqual([row]);
  expect(result.sources).toEqual([source]);
  const [url,headers]=transport.mock.calls[0];
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/customer-access');
  expect(headers.get('host')).toBe('acme.example.com');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('x-erpx-context-assignment')).toBe('assignment');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(headers.get('idempotency-key')).toBeNull();
 });

 it('forwards the selected branch workspace and exact merged detail path',async()=>{
  const branchActor={...actor,branchId:'branch',scope:{kind:'branch' as const,branchSlug:'north'}};
  const branchContext={...context,branchId:'branch',branchSlug:'north'};
  const transport=vi.fn().mockResolvedValue(ok({data:{...detailData,binding:{...row,branch_id:'branch'}},context:branchContext}));
  const access=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),transport);
  await access.detailHistory(incoming(),branchActor,'customer-access-review-1',{...input,branchSlug:'north'});
  const [url,headers]=transport.mock.calls[0];
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/customer-access/customer-access-review-1/detail-history');
  expect(headers.get('x-erpx-workspace-branch')).toBe('north');
 });

 it('surfaces a bounded owner error with its status, code and message',async()=>{
  const transport=vi.fn().mockResolvedValue(new Response(
    JSON.stringify({error:{code:'CUSTOMER_ACCESS_CHANGED',message:'Reload the current access decision.'}}),
    {status:409,headers:{'content-type':'application/json'}},
  ));
  const access=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),transport);
  await expect(access.detailHistory(incoming(),actor,'customer-access-review-1',input))
    .rejects.toMatchObject({code:'CUSTOMER_ACCESS_CHANGED',status:409,message:'Reload the current access decision.'});
 });

 it('rejects foreign scope, duplicate rows, extra keys and changed context',async()=>{
  const foreign=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{rows:[{...row,company_id:'foreign'}],sources:[]},context}),
  ));
  await expect(foreign.workspace(incoming(),actor,input))
    .rejects.toMatchObject({code:'NATIVE_CUSTOMER_ACCESS_RESPONSE_INVALID'});
  const duplicate=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{rows:[row,row],sources:[]},context}),
  ));
  await expect(duplicate.workspace(incoming(),actor,input))
    .rejects.toMatchObject({code:'NATIVE_CUSTOMER_ACCESS_RESPONSE_INVALID'});
  const extra=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{...detailData,binding:{...row,extra:'field'}},context}),
  ));
  await expect(extra.detailHistory(incoming(),actor,'customer-access-review-1',input))
    .rejects.toMatchObject({code:'NATIVE_CUSTOMER_ACCESS_RESPONSE_INVALID'});
  const changed=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),vi.fn().mockResolvedValue(
    ok({data:{rows:[],sources:[]},context:{...context,revision:8}}),
  ));
  await expect(changed.workspace(incoming(),actor,input))
    .rejects.toMatchObject({code:'NATIVE_CUSTOMER_ACCESS_CONTEXT_CHANGED'});
  const unknownHost=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),vi.fn());
  await expect(unknownHost.workspace(incoming({host:'evil.example.com'}),actor,input))
    .rejects.toMatchObject({code:'NATIVE_CUSTOMER_ACCESS_AUTHORITY_INVALID'});
 });

 it('fails closed when the native Customer Authority configuration is absent',()=>{
  const previous=process.env.ERPX_NATIVE_CUSTOMER_ACCESS_CONFIG;
  delete process.env.ERPX_NATIVE_CUSTOMER_ACCESS_CONFIG;
  expect(nativeCustomerAccessAvailable()).toBe(false);
  if(previous!==undefined)process.env.ERPX_NATIVE_CUSTOMER_ACCESS_CONFIG=previous;
 });

 it('rejects an invitation history row from another binding',async()=>{
  const historyRow={id:'customer-portal-invitation-1',binding_id:'other',generation:1,holding_slug:'acme',email:'customer@example.test',state:'queued',token_expires_at:1_800_000_000_000,attempts:0,next_attempt_at:1_799_999_999_000,last_error:null,created_by:'requester',created_at:1_799_999_999_000,sent_at:null,accepted_at:null,accepted_user_id:null};
  const wrongBinding=vi.fn().mockResolvedValue(ok({data:{...detailData,binding:{...row,id:'binding-1'},invitations:[historyRow]},context}));
  const second=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),wrongBinding);
  await expect(second.detailHistory(incoming(),actor,'binding-1',input))
    .rejects.toMatchObject({code:'NATIVE_CUSTOMER_ACCESS_RESPONSE_INVALID'});
 });

 it('reads both immutable histories and purchase controls in one signed request',async()=>{
  const historyRow={id:'customer-portal-invitation-1',binding_id:'binding-1',generation:2,holding_slug:'acme',email:'customer@example.test',state:'queued',token_expires_at:1_800_000_000_000,attempts:0,next_attempt_at:1_799_999_999_000,last_error:null,created_by:'requester',created_at:1_799_999_999_000,sent_at:null,accepted_at:null,accepted_user_id:null};
  const superseded={...historyRow,id:'customer-portal-invitation-0',generation:1,state:'superseded',last_error:'SUPERSEDED'};
  const historyEvent={id:'customer-portal-invite-event-1',invitation_id:'customer-portal-invitation-1',action:'issued',actor_id:'requester',reason:'Invite',created_at:1_799_999_999_000};
  const purchase={newWork:false,settleExisting:true,history:true,revision:'opaque-purchase-revision'};
  const merged={...detailData,binding:{...row,id:'binding-1'},invitations:[historyRow,superseded],invitationEvents:[historyEvent],purchase};
  const transport=vi.fn().mockResolvedValue(ok({data:merged,context}));
  const access=createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config()),transport);
  const result=await access.detailHistory(incoming(),actor,'binding-1',input);
  expect(result).toEqual(merged);
  expect(transport).toHaveBeenCalledTimes(1);
  expect(result.invitations.map(item=>item.generation)).toEqual([2,1]);
  expect(result.invitationEvents).toEqual([historyEvent]);
  const [url]=transport.mock.calls[0];
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/customer-access/binding-1/detail-history');
  transport.mockResolvedValueOnce(ok({data:{...merged,purchase:{...purchase,newWork:'false'}},context}));
  await expect(access.detailHistory(incoming(),actor,'binding-1',input))
    .rejects.toMatchObject({code:'NATIVE_CUSTOMER_ACCESS_RESPONSE_INVALID'});
 });

 it('fails closed before preparing SSR detail when its native selector is absent',async()=>{
  vi.stubEnv('ERPX_NATIVE_CUSTOMER_ACCESS_CONFIG',undefined);
  try {
    await expect(nativeCustomerAccessDetailHistory(actor as never,'binding-1')).rejects.toMatchObject({
      status:503,code:'NATIVE_CUSTOMER_ACCESS_CONFIGURATION_REQUIRED',
    });
  } finally {
    vi.unstubAllEnvs();
  }
 });

 it('maps a malformed configured native selector to a bounded 503 without fallback',async()=>{
  const previous=process.env.ERPX_NATIVE_CUSTOMER_ACCESS_CONFIG;
  process.env.ERPX_NATIVE_CUSTOMER_ACCESS_CONFIG='{not-json';
  await expect(nativeCustomerAccessWorkspace(actor as never)).rejects.toMatchObject({
    status:503,code:'NATIVE_CUSTOMER_ACCESS_UNAVAILABLE',
  });
  if(previous===undefined)delete process.env.ERPX_NATIVE_CUSTOMER_ACCESS_CONFIG;else process.env.ERPX_NATIVE_CUSTOMER_ACCESS_CONFIG=previous;
 });

 it('rejects reserved loopback ports, insecure Holding origins and malformed configuration',()=>{
  expect(()=>createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config({privateBaseUrl:'http://127.0.0.1:3100'})),vi.fn())).toThrow();
  expect(()=>createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config({privateBaseUrl:'http://10.0.0.1:44993'})),vi.fn())).toThrow();
  expect(()=>createNativeCustomerAccessClient(nativeCustomerAccessConfiguration(config({
    holdings:[{origin:'http://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  })),vi.fn())).toThrow();
  expect(()=>nativeCustomerAccessConfiguration('{not-json')).toThrow();
 });

 it('maps transport failures to the retained page status policy',()=>{
  expect(nativeCustomerAccessFailure(new NativeCustomerAccessError('NATIVE_CUSTOMER_ACCESS_CONTEXT_CHANGED')))
    .toMatchObject({status:409,code:'WORK_CONTEXT_CHANGED'});
  expect(nativeCustomerAccessFailure(new NativeCustomerAccessError('NATIVE_CUSTOMER_ACCESS_REQUEST_INVALID')))
    .toMatchObject({status:422,code:'CUSTOMER_ACCESS_REQUEST_INVALID'});
  expect(nativeCustomerAccessFailure(new NativeCustomerAccessError('NATIVE_CUSTOMER_ACCESS_AUTHORITY_INVALID')))
    .toMatchObject({status:503,code:'NATIVE_CUSTOMER_ACCESS_UNAVAILABLE'});
  expect(nativeCustomerAccessFailure(new NativeCustomerAccessError('CUSTOMER_ACCESS_CHANGED',409,'Reload.')))
    .toMatchObject({status:409,code:'CUSTOMER_ACCESS_CHANGED'});
  expect(nativeCustomerAccessFailure(new Error('other'))).toBeUndefined();
 });
});
