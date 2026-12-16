import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
const owner=vi.hoisted(()=>({native:vi.fn()}));
vi.mock("@erpx/platform-runtime-server/public/native-http",()=>({nativeRequest:owner.native}));
vi.mock("@erpx/manage-erpx-server/public/public-origin",()=>({requestPublicOrigin:()=>'https://acme.example.test'}));
vi.mock("@erpx/manage-erpx-server/adapters/public-origin",()=>({requestPublicOrigin:()=>'https://acme.example.test'}));

import {POST as joinPOST} from '@erpx/product-account-ui/routes/api/v1/join/route';
import {GET as workContextGET} from '@erpx/platform-workplace/routes/api/v1/account/work-context/route';
import {GET as frontGET,POST as frontPOST} from '@erpx/platform-workplace/routes/api/v1/front-access/quick-access/route';

const ORIGIN='https://acme.example.test';
const config=()=>vi.stubEnv('ERPX_NATIVE_ACCOUNT_ENTRY_CONFIG',JSON.stringify({
 privateBaseUrl:'http://127.0.0.1:44997',timeoutMs:1000,
 join:[{origin:ORIGIN}],accountQuickAccess:[{origin:ORIGIN}],iam:[{origin:ORIGIN}],
 workContext:[{origin:ORIGIN}],frontQuickAccess:[{origin:ORIGIN}],
}));
function request(path:string,method:string,opts:{body?:unknown;key?:string;origin?:string|null;host?:string}={}){
 const headers=new Headers({host:opts.host??'acme.example.test',cookie:'session=fixture'});
 if(opts.origin!==null)headers.set('origin',opts.origin??ORIGIN);
 if(opts.key)headers.set('Idempotency-Key',opts.key);
 return new Request(`https://acme.example.test${path}`,{method,headers,body:opts.body===undefined?undefined:typeof opts.body==='string'?opts.body:JSON.stringify(opts.body)});
}
beforeEach(()=>{vi.resetAllMocks();config();});
afterEach(()=>{vi.unstubAllEnvs();});

describe('join route native forward',()=>{
 it('POST forwards the exact schema body to the native join path',async()=>{
  owner.native.mockResolvedValue(Response.json({data:{id:'dest-1'}}));
  const response=await joinPOST(request('/api/v1/join','POST',{body:{holding:'acme',token:'t'.repeat(64)}}));
  expect(response.status).toBe(200);
  expect(await response.json()).toMatchObject({data:{id:'dest-1'}});
  expect(response.headers.get('Cache-Control')).toBeNull();
  const [url,init,timeoutMs]=owner.native.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44997/api/v1/join');
  expect(init).toMatchObject({method:'POST',headers:{host:'acme.example.test',cookie:'session=fixture',origin:ORIGIN,'content-type':'application/json'}});
  expect(JSON.parse(init.body)).toEqual({holding:'acme',token:'t'.repeat(64)});
  expect(timeoutMs).toBe(1000);
 });
 it('rejects a foreign origin, a short token, invalid JSON and an over-limit body before any native call',async()=>{
  const foreign=await joinPOST(request('/api/v1/join','POST',{body:{holding:'acme',token:'t'.repeat(64)},origin:'https://outside.example.test'}));
  expect(foreign.status).toBe(403);
  expect(await foreign.json()).toMatchObject({error:{code:'ORIGIN_FORBIDDEN'}});
  const shortToken=await joinPOST(request('/api/v1/join','POST',{body:{holding:'acme',token:'short'}}));
  expect(shortToken.status).toBe(422);
  expect(await shortToken.json()).toMatchObject({error:{code:'VALIDATION_FAILED'}});
  const invalidJson=await joinPOST(request('/api/v1/join','POST',{body:'{nope'}));
  expect(invalidJson.status).toBe(422);
  expect(await invalidJson.json()).toMatchObject({error:{code:'INVALID_JSON'}});
  const oversized=await joinPOST(request('/api/v1/join','POST',{body:'x'.repeat(24_001)}));
  expect(oversized.status).toBe(413);
  expect(await oversized.json()).toMatchObject({error:{code:'INPUT_TOO_LARGE'}});
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('maps a native conflict reply and fails closed without configuration',async()=>{
  owner.native.mockResolvedValueOnce(Response.json({error:{code:'MEMBER_EXISTS',message:'Already a member.'}},{status:409}));
  const conflict=await joinPOST(request('/api/v1/join','POST',{body:{holding:'acme',token:'t'.repeat(64)}}));
  expect(conflict.status).toBe(409);
  expect(await conflict.json()).toMatchObject({error:{code:'MEMBER_EXISTS'}});
  vi.unstubAllEnvs();
  const down=await joinPOST(request('/api/v1/join','POST',{body:{holding:'acme',token:'t'.repeat(64)}}));
  expect(down.status).toBe(503);
  expect(await down.json()).toMatchObject({error:{code:'NATIVE_ACCOUNT_ENTRY_UNAVAILABLE'}});
 });
});

describe('account IAM route retired',()=>{
 it('TS handlers absent and gateway pins live',async()=>{
  const {existsSync}=await import('node:fs'),{readFile}=await import('node:fs/promises');
  expect(existsSync(new URL("../../../products/account/ui/src/routes/api/v1/account/iam/[[...path]]/route.ts",import.meta.url))).toBe(false);
  expect(existsSync(new URL("../../../apps/account/src/app/api/v1/account/iam/[[...path]]/route.ts",import.meta.url))).toBe(false);
  const pins=JSON.parse(await readFile(new URL("../../../scripts/local/native-api-paths.json",import.meta.url),'utf8')) as {platform:{host:string;method:string;path:string}[]},have=new Set(pins.platform.map(x=>x.host+'|'+x.method+'|'+x.path));
  for(const p of ['account-dev-erpx.jesadakorn.com|GET|/api/v1/account/iam','account-dev-erpx.jesadakorn.com|GET|/api/v1/account/iam/emergency/active','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/emergency/activate','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/emergency/revoke','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/mfa/enroll','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/mfa/verify','account-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/sessions/revoke','admin-dev-erpx.jesadakorn.com|POST|/api/v1/account/iam/mfa/verify'])expect(have.has(p),p).toBe(true);
 });
});
describe('work-context route native forward',()=>{
 it('GET forwards from/companyId and sets the native company cookie verbatim',async()=>{
  const cookie='erpx_company_h1=co-1; HttpOnly; SameSite=Lax; Secure; Path=/; Max-Age=31536000; Priority=High';
  owner.native.mockResolvedValue(Response.json({data:workContextData},{headers:{'set-cookie':cookie}}));
  const response=await workContextGET(request('/api/v1/account/work-context?from=%2Fholdings%2Facme%2Fhome&companyId=co-1','GET'));
  expect(response.status).toBe(200);
  expect(await response.json()).toMatchObject({data:{status:'ready',from:'/holdings/acme/home',user:{id:'u1'}}});
  expect(response.headers.get('Cache-Control')).toBe('private, no-store');
  expect(response.headers.get('set-cookie')).toBe(cookie);
  const url=new URL(String(owner.native.mock.calls[0]![0]));
  expect(url.origin+url.pathname).toBe('http://127.0.0.1:44997/api/v1/account/work-context');
  expect(url.searchParams.get('from')).toBe('/holdings/acme/home');
  expect(url.searchParams.get('companyId')).toBe('co-1');
 });
 it('GET without a native cookie outcome sets no cookie',async()=>{
  owner.native.mockResolvedValue(Response.json({data:workContextData}));
  const response=await workContextGET(request('/api/v1/account/work-context?from=%2Fholdings%2Facme%2Fhome','GET'));
  expect(response.status).toBe(200);
  expect(response.headers.get('set-cookie')).toBeNull();
 });
 it('rejects a missing from and an oversized companyId before any native call',async()=>{
  const missing=await workContextGET(request('/api/v1/account/work-context','GET'));
  expect(missing.status).toBe(422);
  const oversized=await workContextGET(request(`/api/v1/account/work-context?from=%2Fholdings%2Facme%2Fhome&companyId=${'c'.repeat(129)}`,'GET'));
  expect(oversized.status).toBe(422);
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('fails closed on a drifted work-context reply',async()=>{
  owner.native.mockResolvedValueOnce(Response.json({data:{...workContextData,status:'bogus'}}));
  const response=await workContextGET(request('/api/v1/account/work-context?from=%2Fholdings%2Facme%2Fhome','GET'));
  expect(response.status).toBe(503);
  expect(await response.json()).toMatchObject({error:{code:'NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID'}});
 });
});

describe('front quick-access route native forward',()=>{
 it('GET forwards to the exact native path and returns the preference',async()=>{
  owner.native.mockResolvedValue(Response.json({data:{pinnedIds:['today'],version:2}}));
  const response=await frontGET(request('/api/v1/front-access/quick-access','GET'));
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({data:{pinnedIds:['today'],version:2}});
  expect(response.headers.get('Cache-Control')).toBe('private, no-store');
  const [url,init]=owner.native.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44997/api/v1/front-access/quick-access');
  expect(init).toMatchObject({method:'GET',headers:{host:'acme.example.test',cookie:'session=fixture',origin:ORIGIN}});
 });
 it('POST allows duplicate pins like the retained Front schema',async()=>{
  owner.native.mockResolvedValue(Response.json({data:{pinnedIds:['a','a'],version:1}}));
  const response=await frontPOST(request('/api/v1/front-access/quick-access','POST',{body:{pinnedIds:['a','a'],expectedVersion:0},key:'front-key-1'}));
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({data:{pinnedIds:['a','a'],version:1}});
  const [,init]=owner.native.mock.calls[0]!;
  expect(init.headers).toMatchObject({'idempotency-key':'front-key-1'});
  expect(JSON.parse(init.body)).toEqual({pinnedIds:['a','a'],expectedVersion:0});
 });
 it('POST rejects foreign or missing origins and a missing key before any native call',async()=>{
  const foreign=await frontPOST(request('/api/v1/front-access/quick-access','POST',{body:{pinnedIds:null,expectedVersion:0},key:'front-key-1',origin:'https://outside.example.test'}));
  expect(foreign.status).toBe(403);
  expect(await foreign.json()).toMatchObject({error:{code:'ORIGIN_FORBIDDEN'}});
  const originless=await frontPOST(request('/api/v1/front-access/quick-access','POST',{body:{pinnedIds:null,expectedVersion:0},key:'front-key-1',origin:null}));
  expect(originless.status).toBe(403);
  const keyless=await frontPOST(request('/api/v1/front-access/quick-access','POST',{body:{pinnedIds:null,expectedVersion:0}}));
  expect(keyless.status).toBe(422);
  expect(await keyless.json()).toMatchObject({error:{code:'IDEMPOTENCY_KEY_REQUIRED'}});
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('POST rejects invalid JSON and an over-limit body before any native call',async()=>{
  const invalidJson=await frontPOST(request('/api/v1/front-access/quick-access','POST',{body:'{nope',key:'front-key-1'}));
  expect(invalidJson.status).toBe(422);
  expect(await invalidJson.json()).toMatchObject({error:{code:'INVALID_JSON'}});
  const oversized=await frontPOST(request('/api/v1/front-access/quick-access','POST',{body:'x'.repeat(256 * 1024 + 1),key:'front-key-1'}));
  expect(oversized.status).toBe(413);
  expect(owner.native).not.toHaveBeenCalled();
 });
 it('keeps the exact picker error for an unregistered Front host and fails closed without configuration',async()=>{
  const unknown=await frontGET(request('/api/v1/front-access/quick-access','GET',{host:'other.example.test'}));
  expect(unknown.status).toBe(404);
  expect(await unknown.json()).toMatchObject({error:{code:'NOT_FOUND',message:'This Front picker is unavailable.'}});
  vi.unstubAllEnvs();
  const down=await frontGET(request('/api/v1/front-access/quick-access','GET'));
  expect(down.status).toBe(503);
  expect(await down.json()).toMatchObject({error:{code:'NATIVE_ACCOUNT_ENTRY_UNAVAILABLE'}});
  expect(owner.native).not.toHaveBeenCalled();
 });
});
