import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';
const h=vi.hoisted(()=>({nativeRequest:vi.fn(),profile:vi.fn(),parse:vi.fn(),key:vi.fn(),authorizer:vi.fn(),reply:{current:():unknown=>({})}}));
vi.mock('server-only',()=>({}));
vi.mock('@erpx/platform-runtime-server/public/native-http',()=>({nativeRequest:h.nativeRequest}));
vi.mock('../../../modules/identity-access/server/src/adapters/native-session',()=>({createIdentitySessionAuthenticator:()=>h.authorizer}));
vi.mock('../../../modules/identity-access/server/src/adapters/account-preference-key',()=>({accountPreferenceKey:h.key}));
vi.mock('../../../modules/identity-access/server/src/adapters/account-profile-native',()=>({nativeAccountProfile:h.profile,parseAccountProfile:h.parse}));
vi.mock('@erpx/platform-runtime-ui/lib/product-hosts',()=>({configuredProductOrigin:()=> 'https://account.example.test',productHostForHost:(host:string)=>host==='account.example.test'?'account':host==='acme.example.test'?'service':null,requestProductOrigin:(audience:string)=>audience==='account'?'https://account.example.test':'https://acme.example.test',ssoAudienceForHost:(host:string)=>host==='account.example.test'?'account':'holding:development:h001:acme.example.test'}));
vi.mock('@erpx/manage-erpx-server/public/public-origin',()=>({requestPublicOrigin:(request:Request)=>new URL(request.url).origin}));
vi.mock('@erpx/platform-runtime-ui/lib/erpx-hosts',()=>({consoleOrigin:()=>null}));
vi.mock('../../../platform/runtime/server/src/public/runtime',()=>({runtimeEnv:async()=>({CONTROL_DB:{},BETTER_AUTH_URL:'https://account.example.test'})}));

const nativeSession={session:{id:'native-session',userId:'native-user',createdAt:'2026-01-01T00:00:00Z',updatedAt:'2026-01-01T00:00:00Z',expiresAt:'2027-01-01T00:00:00Z'},user:{id:'native-user',name:'Synthetic',email:'synthetic@example.test',emailVerified:true,image:null}};
const request=(host:string,method='GET',origin?:string,body?:unknown)=>new Request(`https://${host}/api/v1/account/preferences`,{method,headers:{host,...origin?{origin}:{},...(method==='PATCH'?{'content-type':'application/json'}:{})},...(method==='PATCH'?{body:JSON.stringify(body??{})}:{})});
const rendered={name:'Synthetic',email:'synthetic@example.test',preferences:{language:'en',appearance:'system',version:0}};
let api:typeof import('../../../modules/identity-access/server/src/public/account-preferences');
beforeEach(async()=>{
 vi.clearAllMocks();
 h.reply.current=()=>nativeSession;
 h.key.mockReturnValue('account-key');
 h.profile.mockResolvedValue(rendered);
 h.parse.mockReturnValue(rendered);
 h.authorizer.mockImplementation(async()=>{
  if(process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG===undefined){
   const {ApiError}=await import('@erpx/platform-runtime-server/public/http');
   throw new ApiError(503,'NATIVE_SESSION_CONFIGURATION_REQUIRED','The native Account session is not configured.');
  }
  return h.reply.current();
 });
 h.nativeRequest.mockResolvedValue(new Response(JSON.stringify({data:rendered}),{status:200,headers:{'content-type':'application/json'}}));
 vi.stubEnv('ERPX_NATIVE_ACCOUNT_SESSION_CONFIG','{"privateBaseUrl":"http://127.0.0.1:44817","accountOrigin":"https://account.example.test","holdingOrigins":["https://acme.example.test"],"timeoutMs":1000}');
 vi.stubEnv('ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG','{"privateBaseUrl":"http://127.0.0.1:44817","host":"acme.example.test","holdingSlug":"acme","timeoutMs":10000}');
 api=await import('../../../modules/identity-access/server/src/public/account-preferences');
});
afterEach(()=>vi.unstubAllEnvs());
describe('preferences request native boundary',()=>{
 it('uses native identity for both account and holding reads and retains host checks',async()=>{
  expect((await api.accountProfileRequest(request('account.example.test'))).status).toBe(200);
  expect((await api.accountPreferencesRequest(request('acme.example.test'))).status).toBe(200);
  expect(h.authorizer).toHaveBeenCalledTimes(2);
  expect(h.profile).toHaveBeenCalledTimes(2);
  expect(h.profile).toHaveBeenCalledWith('native-user');
  expect((await api.accountProfileRequest(request('acme.example.test'))).status).toBe(404);
  expect((await api.accountPreferencesRequest(request('unknown.example.test'))).status).toBe(404);
 });
 it('requires native configuration and never falls back for native null or errors',async()=>{
  vi.stubEnv('ERPX_NATIVE_ACCOUNT_SESSION_CONFIG',undefined);
  expect((await api.accountPreferencesRequest(request('acme.example.test'))).status).toBe(503);
  vi.stubEnv('ERPX_NATIVE_ACCOUNT_SESSION_CONFIG','{"privateBaseUrl":"http://127.0.0.1:44817","accountOrigin":"https://account.example.test","holdingOrigins":["https://acme.example.test"],"timeoutMs":1000}');
  h.reply.current=()=>null;
  expect((await api.accountPreferencesRequest(request('acme.example.test'))).status).toBe(401);
  h.reply.current=()=>{throw new Error('unavailable');};
  expect((await api.accountPreferencesRequest(request('acme.example.test'))).status).toBeGreaterThanOrEqual(500);
  expect(h.nativeRequest).not.toHaveBeenCalled();
 });
 it('runs the whole command on the native owner route without a TypeScript transaction',async()=>{
  const response=await api.accountPreferencesRequest(request('acme.example.test','PATCH','https://acme.example.test',{accountKey:'account-key',expectedVersion:0,appearance:'dark'}));
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({data:{key:'account-key',preference:rendered.preferences}});
  expect(h.nativeRequest).toHaveBeenCalledTimes(1);
  const [url,init,timeout]=h.nativeRequest.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:44817/api/v1/holdings/acme/account/preferences');
  expect(init.method).toBe('PATCH');
  expect(timeout).toBe(10000);
  expect(Object.fromEntries(Object.entries(init.headers))).toEqual({
   host:'acme.example.test',
   origin:'https://acme.example.test',
   accept:'application/json',
   'content-type':'application/json',
   'cache-control':'no-cache',
   'x-erpx-context-user':'native-user',
   'x-erpx-context-session':'native-session',
   'x-erpx-preference-host':'acme.example.test',
   'x-erpx-preference-audience':'holding:development:h001:acme.example.test',
  });
  expect(JSON.parse(init.body)).toEqual({accountKey:'account-key',expectedVersion:0,appearance:'dark'});
 });
 it('keeps the central profile command on the same native owner route',async()=>{
  const response=await api.accountProfileRequest(request('account.example.test','PATCH','https://account.example.test',{accountKey:'account-key',name:'Ada',expectedName:'Ada',language:'th',appearance:'dark',expectedVersion:0}));
  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({data:rendered});
  expect(String(h.nativeRequest.mock.calls[0]![0])).toBe('http://127.0.0.1:44817/api/v1/holdings/acme/account/profile');
  expect(h.nativeRequest.mock.calls[0]![1].headers['x-erpx-preference-audience']).toBe('account');
 });
 it('surfaces the native owner error code and status without a fallback',async()=>{
  h.nativeRequest.mockResolvedValue(new Response(JSON.stringify({error:{code:'SESSION_REVOKED',message:'Sign in again to edit your account.'}}),{status:401,headers:{'content-type':'application/json'}}));
  const response=await api.accountPreferencesRequest(request('acme.example.test','PATCH','https://acme.example.test',{accountKey:'account-key',expectedVersion:0,appearance:'dark'}));
  expect(response.status).toBe(401);
  expect(await response.json()).toEqual({error:{code:'SESSION_REVOKED',message:'Sign in again to edit your account.'}});
 });
 it('rejects a foreign PATCH origin before authentication or any native call',async()=>{
  expect((await api.accountPreferencesRequest(request('acme.example.test','PATCH','https://elsewhere.example.test',{accountKey:'account-key',expectedVersion:0,appearance:'dark'}))).status).toBe(403);
  expect(h.authorizer).not.toHaveBeenCalled();
  expect(h.nativeRequest).not.toHaveBeenCalled();
 });
});