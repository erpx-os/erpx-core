import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
const owner=vi.hoisted(()=>({native:vi.fn()}));
vi.mock("@erpx/platform-runtime-server/public/native-http",()=>({nativeRequest:owner.native}));

import {nativeAccountQuickAccess} from '@erpx/identity-access-server/public/native-account-entry';

const config=()=>vi.stubEnv('ERPX_NATIVE_ACCOUNT_ENTRY_CONFIG',JSON.stringify({privateBaseUrl:'http://127.0.0.1:44997',timeoutMs:1000,accountQuickAccess:[{origin:'https://acme.example.test'}]}));
function request(method:string,opts:{host?:string}={}){
 const headers=new Headers({host:opts.host??'acme.example.test',cookie:'session=fixture',origin:'https://acme.example.test'});
 return new Request('https://acme.example.test/api/v1/account/quick-access/work-role',{method,headers});
}
beforeEach(()=>{vi.resetAllMocks();config();owner.native.mockResolvedValue(Response.json({data:{pinnedIds:['access'],version:1}}));});
afterEach(()=>{vi.unstubAllEnvs();});

describe('account quick-access native adapter',()=>{
 it('GET forwards host, origin, cookie and from to the exact native path',async()=>{
  const result=await nativeAccountQuickAccess(request('GET'),'work-role',{from:'/holdings/acme/branches/east/home'});
  expect(result).toEqual({pinnedIds:['access'],version:1});
  expect(owner.native).toHaveBeenCalledTimes(1);
  const [url,init,timeoutMs]=owner.native.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44997/api/v1/account/quick-access/work-role?from=%2Fholdings%2Facme%2Fbranches%2Feast%2Fhome');
  expect(init).toMatchObject({method:'GET',headers:{host:'acme.example.test',cookie:'session=fixture',origin:'https://acme.example.test'}});
  expect(timeoutMs).toBe(1000);
 });
 it('POST forwards the strict body and command key to the exact native path',async()=>{
  const result=await nativeAccountQuickAccess(request('POST'),'security',{change:{pinnedIds:null,expectedVersion:0,requestKey:'account-save-001'}});
  expect(result).toEqual({pinnedIds:['access'],version:1});
  const [url,init]=owner.native.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44997/api/v1/account/quick-access/security');
  expect(init.method).toBe('POST');
  expect(init.headers).toMatchObject({'content-type':'application/json','idempotency-key':'account-save-001'});
  expect(JSON.parse(init.body)).toEqual({pinnedIds:null,expectedVersion:0});
 });
 it('maps a native work-role refusal',async()=>{
  owner.native.mockResolvedValueOnce(Response.json({error:{code:'VALIDATION_FAILED',message:'Select a current workspace to save your shortcuts.'}},{status:422}));
  await expect(nativeAccountQuickAccess(request('GET'),'work-role',{from:'/platform/home'})).rejects.toMatchObject({status:422,code:'VALIDATION_FAILED',message:'Select a current workspace to save your shortcuts.'});
  expect(owner.native).toHaveBeenCalledTimes(1);
 });
 it('fails closed on a duplicate-pin preference reply',async()=>{
  owner.native.mockResolvedValueOnce(Response.json({data:{pinnedIds:['a','a'],version:1}}));
  await expect(nativeAccountQuickAccess(request('GET'),'my-access',{})).rejects.toMatchObject({status:503,code:'NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID'});
 });
 it('rejects an unregistered host before any native call',async()=>{
  await expect(nativeAccountQuickAccess(request('GET',{host:'other.example.test'}),'security',{})).rejects.toMatchObject({status:404,code:'NOT_FOUND'});
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('fails closed when the native entry configuration is absent',async()=>{
  vi.unstubAllEnvs();
  await expect(nativeAccountQuickAccess(request('GET'),'security',{})).rejects.toMatchObject({status:503,code:'NATIVE_ACCOUNT_ENTRY_UNAVAILABLE'});
  expect(owner.native).not.toHaveBeenCalled();
 });
});
