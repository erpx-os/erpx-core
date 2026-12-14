import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
const owner=vi.hoisted(()=>({native:vi.fn()}));
vi.mock("@erpx/platform-runtime-server/public/native-http",()=>({nativeRequest:owner.native}));
vi.mock("@erpx/manage-erpx-server/public/public-origin",()=>({requestPublicOrigin:()=>'https://acme.example.test'}));

import {GET,POST} from '@erpx/product-account-ui/routes/api/v1/account/quick-access/[area]/route';

const config=()=>vi.stubEnv('ERPX_NATIVE_ACCOUNT_ENTRY_CONFIG',JSON.stringify({privateBaseUrl:'http://127.0.0.1:44997',timeoutMs:1000,accountQuickAccess:[{origin:'https://acme.example.test'}]}));
const route=(area:string)=>({params:Promise.resolve({area})});
function request(method:string,area:string,opts:{body?:unknown;key?:string;from?:string;origin?:string|null}={}){
 const headers=new Headers({host:'acme.example.test',cookie:'session=fixture'});
 if(opts.origin!==null)headers.set('origin',opts.origin??'https://acme.example.test');
 if(opts.key)headers.set('Idempotency-Key',opts.key);
 const query=opts.from?`?from=${encodeURIComponent(opts.from)}`:'';
 return new Request(`https://acme.example.test/api/v1/account/quick-access/${area}${query}`,{method,headers,body:opts.body===undefined?undefined:typeof opts.body==='string'?opts.body:JSON.stringify(opts.body)});
}
beforeEach(()=>{vi.resetAllMocks();config();owner.native.mockResolvedValue(Response.json({data:{pinnedIds:['access'],version:1}}));});
afterEach(()=>{vi.unstubAllEnvs();});

describe('account quick-access route native forward',()=>{
 it('GET forwards host, origin, cookie and from to the exact native path',async()=>{
  const response=await GET(request('GET','work-role',{from:'/holdings/acme/branches/east/home'}),route('work-role'));
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({data:{pinnedIds:['access'],version:1}});
  expect(response.headers.get('Cache-Control')).toBe('private, no-store');
  expect(owner.native).toHaveBeenCalledTimes(1);
  const [url,init,timeoutMs]=owner.native.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44997/api/v1/account/quick-access/work-role?from=%2Fholdings%2Facme%2Fbranches%2Feast%2Fhome');
  expect(init).toMatchObject({method:'GET',headers:{host:'acme.example.test',cookie:'session=fixture',origin:'https://acme.example.test'}});
  expect(timeoutMs).toBe(1000);
 });
 it('POST forwards the strict body and command key to the exact native path',async()=>{
  const response=await POST(request('POST','security',{body:{pinnedIds:null,expectedVersion:0},key:'account-save-001'}),route('security'));
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({data:{pinnedIds:['access'],version:1}});
  const [url,init]=owner.native.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44997/api/v1/account/quick-access/security');
  expect(init.method).toBe('POST');
  expect(init.headers).toMatchObject({'content-type':'application/json','idempotency-key':'account-save-001'});
  expect(JSON.parse(init.body)).toEqual({pinnedIds:null,expectedVersion:0});
 });
 it('POST rejects a foreign origin and a malformed command key before any native call',async()=>{
  const foreign=await POST(request('POST','security',{body:{pinnedIds:null,expectedVersion:0},key:'account-save-001',origin:'https://outside.example.test'}),route('security'));
  expect(foreign.status).toBe(403);
  expect(await foreign.json()).toMatchObject({error:{code:'ORIGIN_FORBIDDEN'}});
  const keyless=await POST(request('POST','security',{body:{pinnedIds:null,expectedVersion:0},key:'short'}),route('security'));
  expect(keyless.status).toBe(422);
  expect(await keyless.json()).toMatchObject({error:{code:'COMMAND_KEY_REQUIRED'}});
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('POST rejects duplicate pins, invalid JSON and an over-limit body before any native call',async()=>{
  const dupe=await POST(request('POST','my-access',{body:{pinnedIds:['access','access'],expectedVersion:0},key:'account-save-002'}),route('my-access'));
  expect(dupe.status).toBe(422);
  expect(await dupe.json()).toMatchObject({error:{code:'VALIDATION_FAILED',message:'Choose each shortcut once.'}});
  const invalidJson=await POST(request('POST','my-access',{body:'{nope',key:'account-save-002'}),route('my-access'));
  expect(invalidJson.status).toBe(422);
  expect(await invalidJson.json()).toMatchObject({error:{code:'INVALID_JSON'}});
  const oversized=await POST(request('POST','my-access',{body:'x'.repeat(192_001),key:'account-save-002'}),route('my-access'));
  expect(oversized.status).toBe(413);
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('rejects an unknown area before any native call',async()=>{
  const response=await GET(request('GET','unknown'),route('unknown'));
  expect(response.status).toBe(404);
  expect(await response.json()).toMatchObject({error:{code:'NOT_FOUND',message:'Unknown account area.'}});
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('maps a native work-role refusal and fails closed on an invalid preference reply',async()=>{
  owner.native.mockResolvedValueOnce(Response.json({error:{code:'VALIDATION_FAILED',message:'Select a current workspace to save your shortcuts.'}},{status:422}));
  const denied=await GET(request('GET','work-role',{from:'/platform/home'}),route('work-role'));
  expect(denied.status).toBe(422);
  expect(await denied.json()).toMatchObject({error:{code:'VALIDATION_FAILED',message:'Select a current workspace to save your shortcuts.'}});
  owner.native.mockResolvedValueOnce(Response.json({data:{pinnedIds:['a','a'],version:1}}));
  const invalid=await GET(request('GET','my-access'),route('my-access'));
  expect(invalid.status).toBe(503);
  expect(await invalid.json()).toMatchObject({error:{code:'NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID'}});
 });
 it('fails closed when the native entry configuration is absent',async()=>{
  vi.unstubAllEnvs();
  const response=await GET(request('GET','security'),route('security'));
  expect(response.status).toBe(503);
  expect(await response.json()).toMatchObject({error:{code:'NATIVE_ACCOUNT_ENTRY_UNAVAILABLE'}});
  expect(owner.native).not.toHaveBeenCalled();
 });
});
