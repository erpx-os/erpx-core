import {beforeEach,afterEach,describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
const owner=vi.hoisted(()=>({native:vi.fn()}));
vi.mock("@erpx/platform-runtime-server/public/native-http",()=>({nativeRequest:owner.native}));
vi.mock("@erpx/manage-erpx-server/public/public-origin",()=>({requestPublicOrigin:()=>'https://acme.example.test'}));

import {GET,POST} from '@erpx/product-portal-ui/routes/api/customer-portal/[holdingSlug]/quick-access/route';

const ctx={params:Promise.resolve({holdingSlug:'acme'})};
const config=()=>vi.stubEnv('ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG',JSON.stringify({privateBaseUrl:'http://127.0.0.1:44997',host:'acme.example.test',holdingSlug:'acme',timeoutMs:1000}));
function request(method:string,body?:unknown,key?:string,origin='https://acme.example.test'){
 const headers=new Headers({host:'acme.example.test',origin,cookie:'session=fixture'});
 if(key)headers.set('Idempotency-Key',key);
 return new Request('https://acme.example.test/api/customer-portal/acme/quick-access',{method,headers,body:body===undefined?undefined:typeof body==='string'?body:JSON.stringify(body)});
}
beforeEach(()=>{vi.resetAllMocks();config();owner.native.mockResolvedValue(Response.json({data:{pinnedIds:['order:b1'],version:2}}));});
afterEach(()=>{vi.unstubAllEnvs();});

describe('customer-portal quick-access route native forward',()=>{
 it('GET forwards cookie and host to the exact native path and returns the preference',async()=>{
  const response=await GET(request('GET'),ctx);
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({data:{pinnedIds:['order:b1'],version:2}});
  expect(response.headers.get('Cache-Control')).toBe('private, no-store');
  expect(owner.native).toHaveBeenCalledTimes(1);
  const [url,init,timeoutMs]=owner.native.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44997/api/customer-portal/acme/quick-access');
  expect(init).toMatchObject({method:'GET',headers:{host:'acme.example.test',cookie:'session=fixture',origin:'https://acme.example.test'}});
  expect(timeoutMs).toBe(1000);
 });
 it('POST forwards the strict body and command key to the exact native path',async()=>{
  const response=await POST(request('POST',{pinnedIds:['order:b1'],expectedVersion:1},'cmd-1'),ctx);
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({data:{pinnedIds:['order:b1'],version:2}});
  const [url,init]=owner.native.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44997/api/customer-portal/acme/quick-access');
  expect(init.method).toBe('POST');
  expect(init.headers).toMatchObject({'content-type':'application/json','idempotency-key':'cmd-1'});
  expect(JSON.parse(init.body)).toEqual({pinnedIds:['order:b1'],expectedVersion:1});
 });
 it('POST rejects a foreign origin and a missing command key before any native call',async()=>{
  const foreign=await POST(request('POST',{pinnedIds:null,expectedVersion:0},'cmd-1','https://outside.example.test'),ctx);
  expect(foreign.status).toBe(403);
  expect(await foreign.json()).toMatchObject({error:{code:'ORIGIN_FORBIDDEN'}});
  const keyless=await POST(request('POST',{pinnedIds:null,expectedVersion:0}),ctx);
  expect(keyless.status).toBe(422);
  expect(await keyless.json()).toMatchObject({error:{code:'COMMAND_KEY_REQUIRED'}});
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('POST rejects invalid JSON, unknown fields and an over-limit body before any native call',async()=>{
  const invalidJson=await POST(request('POST','{nope','cmd-1'),ctx);
  expect(invalidJson.status).toBe(422);
  expect(await invalidJson.json()).toMatchObject({error:{code:'INVALID_JSON'}});
  const unknown=await POST(request('POST',{pinnedIds:null,expectedVersion:0,extra:1},'cmd-1'),ctx);
  expect(unknown.status).toBe(422);
  const oversized=await POST(request('POST','x'.repeat(4097),'cmd-1'),ctx);
  expect(oversized.status).toBe(413);
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('maps a native error reply and fails closed on an invalid preference reply',async()=>{
  owner.native.mockResolvedValueOnce(Response.json({error:{code:'SESSION_REVOKED',message:'Revoked.'}},{status:401}));
  const denied=await GET(request('GET'),ctx);
  expect(denied.status).toBe(401);
  expect(await denied.json()).toMatchObject({error:{code:'SESSION_REVOKED'}});
  owner.native.mockResolvedValueOnce(Response.json({data:{pinnedIds:['x'.repeat(201)],version:0}}));
  const invalid=await GET(request('GET'),ctx);
  expect(invalid.status).toBe(503);
  expect(await invalid.json()).toMatchObject({error:{code:'NATIVE_CUSTOMER_PORTAL_RESPONSE_INVALID'}});
 });
 it('fails closed when the native portal configuration is absent',async()=>{
  vi.unstubAllEnvs();
  const response=await GET(request('GET'),ctx);
  expect(response.status).toBe(503);
  expect(await response.json()).toMatchObject({error:{code:'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE'}});
  expect(owner.native).not.toHaveBeenCalled();
 });
});
