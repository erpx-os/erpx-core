import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
const owner=vi.hoisted(()=>({native:vi.fn()}));
vi.mock("@erpx/platform-runtime-server/public/native-http",()=>({nativeRequest:owner.native}));

import {nativeAccountWorkContext,nativeFrontQuickAccess} from '@erpx/identity-access-server/public/native-account-entry';

const ORIGIN='https://acme.example.test';
const config=()=>vi.stubEnv('ERPX_NATIVE_ACCOUNT_ENTRY_CONFIG',JSON.stringify({
 privateBaseUrl:'http://127.0.0.1:44997',timeoutMs:1000,
 join:[{origin:ORIGIN}],accountQuickAccess:[{origin:ORIGIN}],iam:[{origin:ORIGIN}],
 workContext:[{origin:ORIGIN}],frontQuickAccess:[{origin:ORIGIN}],
}));
const workContextData={assignments:[],assignmentId:'a1',canManageErpx:false,canUseWorkspace:true,choices:[],context:{userId:'u1',companyId:'co-1',assignmentId:'a1',revision:1},from:'/holdings/acme/home',requiresWorkspaceSelection:false,revision:1,sameWorkspace:true,status:'ready',user:{id:'u1',name:'Fixture user',email:'fixture@example.test'}};
function request(path:string,method:string,opts:{host?:string}={}){
 const headers=new Headers({host:opts.host??'acme.example.test',cookie:'session=fixture',origin:ORIGIN});
 return new Request(`https://acme.example.test${path}`,{method,headers});
}
beforeEach(()=>{vi.resetAllMocks();config();});
afterEach(()=>{vi.unstubAllEnvs();});

describe('account IAM route retired',()=>{
 it('TS handlers absent and gateway pins live',async()=>{
  const {existsSync}=await import('node:fs'),{readFile}=await import('node:fs/promises');
  expect(existsSync(new URL("../../../products/account/ui/src/routes/api/v1/account/iam/[[...path]]/route.ts",import.meta.url))).toBe(false);
  expect(existsSync(new URL("../../../apps/account/src/app/api/v1/account/iam/[[...path]]/route.ts",import.meta.url))).toBe(false);
  const pins=JSON.parse(await readFile(new URL("../../../scripts/local/native-api-paths.json",import.meta.url),'utf8')) as {platform:{host:string;method:string;path:string}[]},have=new Set(pins.platform.map(x=>x.host+'|'+x.method+'|'+x.path));
  for(const p of ['account-dev-erpx.jesadakorn.com|GET|/api/v1/account/iam','account-dev-erpx.jesadakorn.com|GET|/api/v1/account/iam/emergency/active','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/emergency/activate','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/emergency/revoke','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/mfa/enroll','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/mfa/verify','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/sessions/revoke','admin-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/mfa/verify'])expect(have.has(p),p).toBe(true);
 });
});
describe('work-context native adapter',()=>{
 it('GET forwards from/companyId and sets the native company cookie verbatim',async()=>{
  const cookie='erpx_company_h1=co-1; HttpOnly; SameSite=Lax; Secure; Path=/; Max-Age=31536000; Priority=High';
  owner.native.mockResolvedValue(Response.json({data:workContextData},{headers:{'set-cookie':cookie}}));
  const result=await nativeAccountWorkContext(request('/api/v1/account/work-context?from=%2Fholdings%2Facme%2Fhome&companyId=co-1','GET'),{from:'/holdings/acme/home',companyId:'co-1'});
  expect(result.data).toMatchObject({status:'ready',from:'/holdings/acme/home',user:{id:'u1'}});
  expect(result.setCookie).toBe(cookie);
  const url=new URL(String(owner.native.mock.calls[0]![0]));
  expect(url.origin+url.pathname).toBe('http://127.0.0.1:44997/api/v1/account/work-context');
  expect(url.searchParams.get('from')).toBe('/holdings/acme/home');
  expect(url.searchParams.get('companyId')).toBe('co-1');
 });
 it('GET without a native cookie outcome sets no cookie',async()=>{
  owner.native.mockResolvedValue(Response.json({data:workContextData}));
  const result=await nativeAccountWorkContext(request('/api/v1/account/work-context?from=%2Fholdings%2Facme%2Fhome','GET'),{from:'/holdings/acme/home'});
  expect(result.data.status).toBe('ready');
  expect(result.setCookie).toBeNull();
 });
 it('rejects an unregistered host before any native call',async()=>{
  await expect(nativeAccountWorkContext(request('/api/v1/account/work-context?from=%2Fholdings%2Facme%2Fhome','GET',{host:'other.example.test'}),{from:'/holdings/acme/home'})).rejects.toMatchObject({status:404,code:'NOT_FOUND'});
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('fails closed on a drifted work-context reply',async()=>{
  owner.native.mockResolvedValueOnce(Response.json({data:{...workContextData,status:'bogus'}}));
  await expect(nativeAccountWorkContext(request('/api/v1/account/work-context?from=%2Fholdings%2Facme%2Fhome','GET'),{from:'/holdings/acme/home'})).rejects.toMatchObject({status:503,code:'NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID'});
 });
 it('fails closed without configuration',async()=>{
  vi.unstubAllEnvs();
  await expect(nativeAccountWorkContext(request('/api/v1/account/work-context?from=%2Fholdings%2Facme%2Fhome','GET'),{from:'/holdings/acme/home'})).rejects.toMatchObject({status:503,code:'NATIVE_ACCOUNT_ENTRY_UNAVAILABLE'});
  expect(owner.native).not.toHaveBeenCalled();
 });
});

describe('front quick-access native adapter',()=>{
 it('GET forwards to the exact native path and returns the preference',async()=>{
  owner.native.mockResolvedValue(Response.json({data:{pinnedIds:['today'],version:2}}));
  const result=await nativeFrontQuickAccess(request('/api/v1/front-access/quick-access','GET'));
  expect(result).toEqual({pinnedIds:['today'],version:2});
  const [url,init]=owner.native.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44997/api/v1/front-access/quick-access');
  expect(init).toMatchObject({method:'GET',headers:{host:'acme.example.test',cookie:'session=fixture',origin:ORIGIN}});
 });
 it('POST allows duplicate pins like the retained Front schema',async()=>{
  owner.native.mockResolvedValue(Response.json({data:{pinnedIds:['a','a'],version:1}}));
  const result=await nativeFrontQuickAccess(request('/api/v1/front-access/quick-access','POST'),{pinnedIds:['a','a'],expectedVersion:0,requestKey:'front-key-1'});
  expect(result).toEqual({pinnedIds:['a','a'],version:1});
  const [,init]=owner.native.mock.calls[0]!;
  expect(init.headers).toMatchObject({'idempotency-key':'front-key-1'});
  expect(JSON.parse(init.body)).toEqual({pinnedIds:['a','a'],expectedVersion:0});
 });
 it('keeps the exact picker error for an unregistered Front host and fails closed without configuration',async()=>{
  await expect(nativeFrontQuickAccess(request('/api/v1/front-access/quick-access','GET',{host:'other.example.test'}))).rejects.toMatchObject({status:404,code:'NOT_FOUND',message:'This Front picker is unavailable.'});
  expect(owner.native).not.toHaveBeenCalled();
  vi.unstubAllEnvs();
  await expect(nativeFrontQuickAccess(request('/api/v1/front-access/quick-access','GET'))).rejects.toMatchObject({status:503,code:'NATIVE_ACCOUNT_ENTRY_UNAVAILABLE'});
  expect(owner.native).not.toHaveBeenCalled();
 });
});
