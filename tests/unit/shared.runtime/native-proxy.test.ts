import { afterEach,beforeEach,it,expect,vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { gwCount, gwExpand, gwIsNative, gwPlatform, gwPrefixes, gwTemplateMatches, gwTemplates, type GwFamily } from "@erpx/platform-runtime-server/public/gateway-native-templates";
import { r3Direct, r3DirectIsNative, r3Pin, r3PinExpand, r3PinIsNative, r3Transport, r3TransportIsNative } from "@erpx/platform-runtime-server/public/r3-templates";
import { proxy as accountProxy } from "../../../apps/account/src/proxy";
import { appProxy } from "../../../scripts/local/app-proxy";
import { NextRequest } from 'next/server';
import { proxy } from "@erpx/platform-workplace/proxy";
import { marketingConsoleUrl } from "@erpx/platform-runtime-ui/lib/erpx-hosts";
import { productIds, sharedHostKeys } from "@erpx/commercial-server/public/product-registry";
import { applicationUrl, applicationOrigin, adminCompanyHandoff, accountRecoveryDeliveryUrl } from "@erpx/platform-runtime-ui/lib/application-origins";
import { parseHoldingRoute } from "@erpx/platform-contracts/holding-hosts";
import { holdingGatewayApp } from "../../../scripts/local/holding-gateway";
import { marketingPublicRoute, nativeApiPath, proxyNativeMarketingPublic } from "../../../scripts/local/native-api-proxy";
import { expandNativeApiPaths, loadNativeApiPaths } from "../../../scripts/local/native-api-paths";
import type { IncomingMessage, ServerResponse } from 'node:http';
afterEach(()=>vi.unstubAllEnvs());
beforeEach(()=>{
 vi.stubEnv('ERPX_MARKETING_ORIGIN','');
 vi.stubEnv('ERPX_PRODUCT_ROUTING','disabled');
 vi.stubEnv('ERPX_CONSOLE_RETIRED','disabled');
});
it('admits exact shared account switcher handlers before the owned Front operational parser without widening legacy or provider routes',()=>{
 vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 vi.stubEnv('ERPX_FRONT_POS_ORIGIN','https://dev-pos.jesadakorn.com');vi.stubEnv('ERPX_FRONT_PMS_ORIGIN','https://dev-pms.jesadakorn.com');
 const request=(host:string,path:string,method='GET')=>proxy(new NextRequest('http://127.0.0.1:3100'+path,{method,headers:{host}}));
 for(const app of ['pos','pms']){
  const host=app+'-dev-erpx.jesadakorn.com';
  for(const [path,method] of [['/account/continue?next=%2F','GET'],['/api/v1/account/switcher-context?check=1','GET'],['/api/v1/account/role-selection','POST']]){
   const response=request(host,path,method);expect(response.headers.get('x-middleware-next')).toBe('1');expect(response.headers.get('x-middleware-rewrite')).toBeNull();expect(response.headers.get('location')).toBeNull();
  }
  expect(request(host,'/api/v1/account/switcher-context','POST').status).toBe(404);expect(request(host,'/api/v1/account/role-selection').status).toBe(404);
  for(const path of ['/api/v1/account/device-accounts','/api/v1/platform/context','/api/v1/holdings/acme/finance/invoices','/api/v1/account/switcher-context/extra'])expect(request(host,path).status).toBe(404);
  expect(request('dev-'+app+'.jesadakorn.com','/api/v1/account/switcher-context').status).toBe(404);
 }
});
it('temporarily preserves scoped Support GET aliases on the same development surface without redirecting mutations',()=>{
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-dev-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');
 vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 const query='?q=printer&tag=one&tag=two&return=view%3Dactions';
 const bases=['/holdings/acme','/holdings/acme/branches/bangkok','/holdings/acme/departments/finance','/holdings/acme/branches/bangkok/departments/finance'];
 for(const base of bases)for(const method of ['GET','HEAD']){
  const response=proxy(new NextRequest('http://127.0.0.1:3100'+base+'/support'+query,{method,headers:{host:'console-dev-erpx.jesadakorn.com'}}));
  expect(response.status).toBe(307);
  expect(response.headers.get('location')).toBe('https://console-dev-erpx.jesadakorn.com'+base+'/customers-sales/customers/service/cases'+query);
  expect(response.headers.get('cache-control')).toBe('private, no-store');
 }
 for(const method of ['POST','PUT','PATCH','DELETE']){
  const response=proxy(new NextRequest('http://127.0.0.1:3100/holdings/acme/support'+query,{method,headers:{host:'console-dev-erpx.jesadakorn.com'}}));
  expect(response.headers.get('location')).toBeNull();
 }
 const api=proxy(new NextRequest('http://127.0.0.1:3100/api/v1/holdings/acme/support'+query,{headers:{host:'console-dev-erpx.jesadakorn.com'}}));
 expect(api.headers.get('location')).toBeNull();
});
it('temporarily redirects only the enabled legacy Console entry to Apps, preserving queries and all owner endpoints',()=>{
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-dev-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_ENVIRONMENT','local');
 vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');
 vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');
 vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 const request=(path:string,method='GET',host='console-dev-erpx.jesadakorn.com')=>proxy(new NextRequest('http://127.0.0.1:3100'+path,{method,headers:{host}}));
 for(const method of ['GET','HEAD']){
  const response=request('/?ref=bookmark&tag=one&tag=two',method);
  expect(response.status).toBe(307);
  expect(response.headers.get('location')).toBe('https://apps-dev-erpx.jesadakorn.com/?ref=bookmark&tag=one&tag=two');
  expect(response.headers.get('cache-control')).toBe('private, no-store');
 }
 for(const path of ['/api/health','/api/auth/get-session','/login','/holdings/acme/home']){
  expect(request(path).headers.get('location')).toBeNull();
 }
 expect(request('/','POST').headers.get('location')).toBeNull();
 expect(request('/','GET','127.0.0.1:3100').headers.get('location')).toBeNull();
 for(const environment of ['production','staging']){
  vi.stubEnv('ERPX_ENVIRONMENT',environment);
  expect(request('/').headers.get('location')).toBeNull();
 }
 vi.stubEnv('ERPX_ENVIRONMENT','local');
 for(const flag of ['ERPX_PRODUCT_ROUTING','ERPX_PRODUCT_SSO']){
  vi.stubEnv(flag,'disabled');
  expect(request('/').headers.get('location')).toBeNull();
  vi.stubEnv(flag,'enabled');
 }
});
it('serves shared product icons on new Front hosts without opening operational or provider routes',()=>{
 vi.stubEnv('ERPX_ENVIRONMENT','local');
 vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');
 vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');
 vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 const request=(host:string,path:string)=>proxy(new NextRequest('http://127.0.0.1:3100'+path,{headers:{host}}));
 for(const host of ['pos-dev-erpx.jesadakorn.com','pms-dev-erpx.jesadakorn.com']){
  for(const path of ['/icon.svg','/apple-icon.png','/icon-192.png']){
   const response=request(host,path);
   expect(response.status).toBe(200);
   expect(response.headers.get('x-middleware-next')).toBe('1');
   expect(response.headers.get('x-middleware-rewrite')).toBeNull();
  }
  expect(request(host,'/favicon.ico').headers.get('location')).toContain('/icon/192');
  expect(request(host,'/holdings/acme/finance').status).toBe(404);
  expect(request(host,'/api/v1/platform/operations/provision').status).toBe(404);
  expect(request(host,'/icon.svg/private').status).toBe(404);
 }
 expect(request('pos.dev-erpx.jesadakorn.com','/icon.svg').status).toBe(421);
});
it('keeps branch rewrites on the loopback origin and replaces caller scope headers',()=>{
 vi.stubEnv('__NEXT_NO_MIDDLEWARE_URL_NORMALIZE','true');
 const request=new NextRequest('http://127.0.0.1:3101/api/v1/holdings/acme/branches/bangkok/people/people/person?x=1',
  {headers:{'x-erpx-workspace-kind':'holding','x-erpx-department-slug':'forged'}});
 const response=proxy(request);
 expect(response.headers.get('x-middleware-rewrite')).toBe('http://127.0.0.1:3101/api/v1/holdings/acme/people/people/person?x=1');
 expect(response.headers.get('x-middleware-request-x-erpx-workspace-kind')).toBe('branch');
 expect(response.headers.get('x-middleware-request-x-erpx-branch-slug')).toBe('bangkok');
 expect(response.headers.get('x-middleware-request-x-erpx-department-slug')).toBeNull();
});
it('keeps user query parameters in recovery destinations and excludes the internal RSC request key',()=>{
 const request=new NextRequest('http://127.0.0.1:3100/holdings/acme/finance/invoices?new=1&tag=review&tag=draft&_rsc=internal',
  {headers:{'x-erpx-page-path':'/holdings/forged/home'}});
 const response=proxy(request);
 expect(response.headers.get('x-middleware-request-x-erpx-page-path')).toBe('/holdings/acme/finance/invoices?new=1&tag=review&tag=draft');
});
it('rejects foreign hosts, redirects HTTP and sets secure workspace cookies in production',()=>{
 vi.stubEnv('NODE_ENV','production');vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://erpx.jesadakorn.com');
 expect(proxy(new NextRequest('http://127.0.0.1:3101/login',{headers:{host:'evil.example'}})).status).toBe(421);
 const response=proxy(new NextRequest('http://127.0.0.1:3101/login',{headers:{host:'erpx.jesadakorn.com','x-forwarded-proto':'http'}}));
 expect(response.status).toBe(308);expect(response.headers.get('location')).toBe('https://erpx.jesadakorn.com/login');
 const workspace=proxy(new NextRequest('http://127.0.0.1:3101/holdings/acme/home',{headers:{host:'erpx.jesadakorn.com','x-forwarded-proto':'https'}}));
 expect(workspace.cookies.get('erpx_last_workspace')).toMatchObject({secure:true,httpOnly:true});
 expect(workspace.cookies.get('erpx_last_workspace')?.domain).toBeUndefined();
});
it('keeps PMS and POS hosts inside their own Front routes',()=>{
 vi.stubEnv('__NEXT_NO_MIDDLEWARE_URL_NORMALIZE','true');
 vi.stubEnv('NODE_ENV','production');
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://erpx.jesadakorn.com');
 vi.stubEnv('ERPX_FRONT_PMS_ORIGIN','https://stage-pms.jesadakorn.com');
 vi.stubEnv('ERPX_FRONT_POS_ORIGIN','https://stage-pos.jesadakorn.com');
 const request=(host:string,route:string)=>proxy(new NextRequest('https://127.0.0.1:3103'+route,{headers:{host,'x-forwarded-proto':'https'}}));
 expect(request('unknown.jesadakorn.com','/api/health').status).toBe(421);
 expect(request('127.0.0.1:3103','/api/health').status).toBe(200);
 expect(proxy(new NextRequest('http://127.0.0.1:3103/api/health',{headers:{host:'127.0.0.1:3103','x-forwarded-proto':'http'}})).status).toBe(200);
 expect(request('127.0.0.1:3103','/holdings/acme').status).toBe(421);
 expect(request('stage-pms.jesadakorn.com','/holdings/acme').status).toBe(404);
 expect(request('stage-pms.jesadakorn.com','/api/v1/front/acme/acme-co/pos').status).toBe(404);
 expect(request('stage-pos.jesadakorn.com','/api/v1/front/acme/acme-co/pms').status).toBe(404);
 expect(request('stage-pos.jesadakorn.com','/api/v1/front-access/quick-access').status).toBe(200);
 expect(request('stage-pms.jesadakorn.com','/api/v1/front-access/quick-access').status).toBe(200);
 expect(request('stage-pos.jesadakorn.com','/erpx-push-sw.js').status).toBe(200);
 expect(request('stage-pms.jesadakorn.com','/erpx-push-sw.js').status).toBe(200);
 expect(request('stage-pos.jesadakorn.com','/api/v1/holdings/acme/branches/bangkok/push').headers.get('x-middleware-rewrite')).toBe('https://127.0.0.1:3103/api/v1/holdings/acme/push');
 expect(request('stage-pms.jesadakorn.com','/api/v1/holdings/acme/push').status).toBe(200);
 expect(request('stage-pos.jesadakorn.com','/api/v1/holdings/acme/branches/bangkok/finance').status).toBe(404);
 expect(request('stage-pms.jesadakorn.com','/api/v1/holdings/acme/branches/bangkok/push/other').status).toBe(404);
 expect(request('erpx.jesadakorn.com','/api/v1/front-access/quick-access').status).toBe(404);
 expect(request('stage-pos.jesadakorn.com','/api/v1/front-access/other').status).toBe(404);
 const roleCheck=request('stage-pms.jesadakorn.com','/api/v1/front/acme/acme-co/pms/roles');
 expect(roleCheck.status).toBe(200);
 expect(roleCheck.headers.get('x-middleware-request-x-erpx-front-company')).toBe('acme-co');
 expect(request('stage-pms.jesadakorn.com','/api/auth/sign-up/email').status).toBe(404);
 expect(request('erpx.jesadakorn.com','/api/v1/front/acme/acme-co/pms').status).toBe(404);
 expect(request('stage-pms.jesadakorn.com','/acme/acme-co/holding/dashboard').headers.get('x-middleware-rewrite')).toBe('https://127.0.0.1:3103/front/acme/acme-co/pms/holding/dashboard');
 expect(request('erpx.jesadakorn.com','/front/acme/acme-co/pms/holding').headers.get('location')).toBe('https://stage-pms.jesadakorn.com/acme/acme-co/holding');
 expect(request('stage-pms.jesadakorn.com','/front/acme/acme-co/pos/holding').status).toBe(404);
});
it('serves marketing only on the public host and sends old page links to the console',()=>{
 vi.stubEnv('NODE_ENV','production');
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-dev-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_MARKETING_ORIGIN','https://dev-erpx.jesadakorn.com');
 const request=(host:string,path:string,method='GET')=>proxy(new NextRequest('https://127.0.0.1:3100'+path,{method,headers:{host,'x-forwarded-proto':'https'}}));
 const home=request('dev-erpx.jesadakorn.com','/');
 expect(home.headers.get('x-middleware-rewrite')).toBe('https://localhost:3100/marketing');
 expect(home.headers.get('x-robots-tag')).toBe('noindex, nofollow');
 const deep=request('dev-erpx.jesadakorn.com','/book/acme?arrival=2026-10-01');
 expect(deep.status).toBe(308);
 expect(deep.headers.get('location')).toBe('https://console-dev-erpx.jesadakorn.com/book/acme?arrival=2026-10-01');
 expect(request('dev-erpx.jesadakorn.com','/api/auth/get-session').status).toBe(404);
 expect(request('dev-erpx.jesadakorn.com','/_next/static/chunks/site.js').status).toBe(200);
 expect(request('dev-erpx.jesadakorn.com','/api/v1/stripe/webhook').status).toBe(404);
 expect(request('dev-erpx.jesadakorn.com','/api/v1/stripe/webhook','POST').status).toBe(404);
 expect(request('dev-erpx.jesadakorn.com','/api/pos/stripe/webhook','POST').status).toBe(404);
 expect(request('console-dev-erpx.jesadakorn.com','/marketing').status).toBe(404);
 expect(request('console-dev-erpx.jesadakorn.com','/login').status).toBe(200);
 expect(request('dev-erpx.jesadakorn.com','/robots.txt').status).toBe(200);
 expect(request('dev-erpx.jesadakorn.com','/sitemap.xml').status).toBe(404);
});
it('indexes only the staging marketing homepage',()=>{
 vi.stubEnv('NODE_ENV','production');
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_MARKETING_ORIGIN','https://erpx.jesadakorn.com');
 const request=(host:string,path:string)=>proxy(new NextRequest('https://127.0.0.1:3103'+path,{headers:{host,'x-forwarded-proto':'https'}}));
 expect(request('erpx.jesadakorn.com','/').headers.get('x-robots-tag')).toBeNull();
 expect(request('erpx.jesadakorn.com','/sitemap.xml').status).toBe(200);
 expect(request('console-erpx.jesadakorn.com','/sitemap.xml').status).toBe(404);
 expect(request('erpx.jesadakorn.com','/legal-portal/acme?token=sample').headers.get('location')).toBe('https://console-erpx.jesadakorn.com/legal-portal/acme?token=sample');
});
it('keeps unusual old paths on the configured console host',()=>{
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-erpx.jesadakorn.com');
 expect(marketingConsoleUrl('//elsewhere.example/path','?ref=old').href)
  .toBe('https://console-erpx.jesadakorn.com//elsewhere.example/path?ref=old');
});
it('serves the shared Thai font assets and read-only signed-in time preference on Front without exposing account commands',()=>{
 vi.stubEnv('NODE_ENV','production');
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-dev-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_FRONT_POS_ORIGIN','https://pos-dev-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_FRONT_PMS_ORIGIN','https://pms-dev-erpx.jesadakorn.com');
 const request=(host:string,path:string,method='GET')=>proxy(new NextRequest('https://127.0.0.1:3104'+path,{method,headers:{host,'x-forwarded-proto':'https'}}));
 for(const host of ['pos-dev-erpx.jesadakorn.com','pms-dev-erpx.jesadakorn.com']){
  for(const font of ['NotoSansThai.ttf','NotoSansThai.woff2','NotoSansThaiOther.woff2'])expect(request(host,'/fonts/'+font).status).toBe(200);
  expect(request(host,'/api/v1/account/time-preference').status).toBe(200);
  expect(request(host,'/api/v1/account/time-preference','PATCH').status).toBe(404);
  expect(request(host,'/api/v1/account/security').status).toBe(404);
  expect(request(host,'/fonts/private.woff2').status).toBe(404);
 }
});

it('allows the exact personal preference endpoint on every development product, including Front, while retaining host boundaries',()=>{
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-dev-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');
 vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 vi.stubEnv('ERPX_FRONT_POS_ORIGIN','https://pos-dev-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_FRONT_PMS_ORIGIN','https://pms-dev-erpx.jesadakorn.com');
 const keys=[...productIds,...sharedHostKeys];
 const request=(key:string,path:string,method='GET')=>proxy(new NextRequest('http://127.0.0.1:3100'+path,{method,headers:{host:`${key}-dev-erpx.jesadakorn.com`}}));
 for(const key of keys)for(const method of ['GET','PATCH']){
  const response=request(key,'/api/v1/account/preferences',method);
  expect(response.status,`${key} ${method}`).toBe(200);
  expect(response.headers.get('location')).toBeNull();
  expect(response.headers.get('cache-control')).toBe('private, no-store');
 }
 for(const key of ['pos','pms','apps','booking','portal','legal-portal','forms']){
  expect(request(key,'/api/v1/account/profile').status).toBe(404);
  expect(request(key,'/api/v1/account/preferences/extra').status).toBe(404);
 }
});

it('returns an early 404 for retired UI destinations across Platform and every Holding scope without redirects or rewrites',()=>{
 vi.stubEnv('__NEXT_NO_MIDDLEWARE_URL_NORMALIZE','true');
 const scopes=['/platform','/holdings/acme','/holdings/acme/branches/bangkok','/holdings/acme/departments/finance','/holdings/acme/branches/bangkok/departments/finance'];
 const destinations=['modules','modules/finance/ledger','records/finance/new','records/finance/record-1','preview/records/finance/sample-record'];
 for(const method of ['GET','HEAD'])for(const scope of scopes)for(const destination of destinations)for(const suffix of ['','/','?q=review&_rsc=stream']){
  const path=`${scope}/${destination}${suffix}`;
  const response=proxy(new NextRequest('http://127.0.0.1:3102'+path,{method}));
  expect(response.status,`${method} ${path}`).toBe(404);
  expect(response.headers.get('location')).toBeNull();
  expect(response.headers.get('x-middleware-rewrite')).toBeNull();
  expect(response.headers.get('x-middleware-next')).toBeNull();
  expect(response.cookies.get('erpx_last_workspace')).toBeUndefined();
 }
});
it('preserves live routes, prefix lookalikes and records APIs while rejecting only retired UI destination segments',()=>{
 vi.stubEnv('__NEXT_NO_MIDDLEWARE_URL_NORMALIZE','true');
 const destinations=['home','finance','projects','modules-extra','records-extra','preview/requests','preview/records-extra'];
 const scopes=[{base:'/holdings/acme',kind:'holding'},{base:'/holdings/acme/branches/bangkok',kind:'branch'},{base:'/holdings/acme/departments/finance',kind:'department'},{base:'/holdings/acme/branches/bangkok/departments/finance',kind:'department'}];
 for(const method of ['GET','HEAD']){
  for(const destination of destinations){
   const platform=proxy(new NextRequest(`http://127.0.0.1:3102/platform/${destination}?q=review`,{method}));
   expect(platform.status).toBe(200);
   expect(platform.headers.get('location')).toBeNull();
   expect(platform.headers.get('x-middleware-next')).toBe('1');
   expect(platform.headers.get('x-middleware-request-x-erpx-page-path')).toBe(`/platform/${destination}?q=review`);
   expect(platform.cookies.get('erpx_last_workspace')?.value).toBe(method==='GET'?`/platform/${destination}`:undefined);
  }
  for(const scope of scopes)for(const api of [false,true])for(const destination of api?['records/finance/new','modules/finance/ledger','preview/records/finance/sample-record']:destinations){
   const path=`${api?'/api/v1':''}${scope.base}/${destination}`;
   const response=proxy(new NextRequest(`http://127.0.0.1:3102${path}?q=review`,{method,headers:{'x-erpx-workspace-kind':'forged','x-erpx-department-slug':'forged'}}));
   expect(response.status,`${method} ${path}`).toBe(200);
   expect(response.headers.get('location')).toBeNull();
   expect(response.headers.get('x-middleware-request-x-erpx-workspace-kind')).toBe(scope.kind);
   expect(response.headers.get('x-middleware-request-x-erpx-api')).toBe(String(api));
   expect(response.headers.get('x-middleware-request-x-erpx-method')).toBe(method);
   expect(response.headers.get('x-middleware-request-x-erpx-destination')).toBe(destination);
   expect(response.headers.get('x-middleware-request-x-erpx-page-path')).toBe(`${path}?q=review`);
   expect(response.headers.get('x-middleware-request-x-erpx-branch-slug')).toBe(scope.base.includes('/branches/')?'bangkok':null);
   expect(response.headers.get('x-middleware-request-x-erpx-department-slug')).toBe(scope.kind==='department'?'finance':null);
   expect(response.headers.get('x-middleware-rewrite')).toBe(scope.kind==='holding'?null:`http://127.0.0.1:3102${api?'/api/v1':''}/holdings/acme/${destination}?q=review`);
   expect(response.headers.get('x-middleware-next')).toBe(scope.kind==='holding'?'1':null);
   expect(response.cookies.get('erpx_last_workspace')?.value).toBe(!api&&method==='GET'?path:undefined);
  }
  const platformApi=proxy(new NextRequest('http://127.0.0.1:3102/api/v1/platform/records/finance/new',{method}));
  expect(platformApi.status).toBe(200);
  expect(platformApi.headers.get('x-middleware-next')).toBe('1');
  expect(platformApi.headers.get('x-middleware-request-x-erpx-method')).toBe(method);
 }
});

it('routes owned Front launch to its GET handler while legacy Front and owner mutation paths keep their original parser',()=>{
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-dev-erpx.jesadakorn.com');vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');vi.stubEnv('ERPX_FRONT_POS_ORIGIN','https://dev-pos.jesadakorn.com');
 const request=(host:string,path:string)=>proxy(new NextRequest('http://127.0.0.1:3100'+path,{headers:{host}}));
 const owned=request('pos-dev-erpx.jesadakorn.com','/launch?companyId=c1&next=review');expect(owned.headers.get('x-middleware-next')).toBe('1');expect(owned.headers.get('location')).toBeNull();expect(request('dev-pos.jesadakorn.com','/launch').status).toBe(404);expect(request('pos-dev-erpx.jesadakorn.com','/api/v1/platform/commercial').status).toBe(404);expect(request('pos-dev-erpx.jesadakorn.com','/api/v1/holdings/acme/finance/invoices').status).toBe(404);
});


it('serves same-owner backoffice and scoped commands only on the new Front product host, replacing forged Front scope without mutation redirects',()=>{
 vi.stubEnv('__NEXT_NO_MIDDLEWARE_URL_NORMALIZE','true');
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-dev-erpx.jesadakorn.com');vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 vi.stubEnv('ERPX_FRONT_POS_ORIGIN','https://dev-pos.jesadakorn.com');vi.stubEnv('ERPX_FRONT_PMS_ORIGIN','https://dev-pms.jesadakorn.com');
 const request=(app:string,path:string,method='GET',legacy=false)=>proxy(new NextRequest('http://127.0.0.1:3100'+path,{method,headers:{host:legacy?'dev-'+app+'.jesadakorn.com':app+'-dev-erpx.jesadakorn.com','x-erpx-front-company':'forged','x-erpx-front-app':app==='pos'?'pms':'pos','x-erpx-workspace-kind':'holding'}}));
 for(const app of ['pos','pms']){
  const path='/holdings/acme/branches/b1/'+app+'/settings?property=h1&tag=one&tag=two&_rsc=private';
  const page=request(app,path);expect(page.status).toBe(200);expect(page.headers.get('x-middleware-rewrite')).toContain('/holdings/acme/'+app+'/settings?');expect(page.headers.get('x-middleware-request-x-erpx-workspace-kind')).toBe('branch');expect(page.headers.get('x-middleware-request-x-erpx-front-company')).toBeNull();expect(page.headers.get('x-middleware-request-x-erpx-front-app')).toBeNull();expect(page.headers.get('x-middleware-request-x-erpx-page-path')).toBe(path.replace('&_rsc=private',''));expect(page.headers.get('cache-control')).toBe('private, no-store');
  for(const method of ['GET','POST','PATCH','DELETE']){
   const api=request(app,'/api/v1/holdings/acme/branches/b1/'+app,method);expect(api.status).toBe(200);expect(api.headers.get('location')).toBeNull();expect(api.headers.get('x-middleware-request-x-erpx-method')).toBe(method);
  }
  for(const shared of ['navigation','assignments/active','money','attachment-sets','attachment-links/link1/content','records/search'])expect(request(app,'/api/v1/holdings/acme/'+shared).status).toBe(200);
  expect(request(app,'/choose-work-role?companyId=c1&next=review').headers.get('x-middleware-next')).toBe('1');
  expect(request(app,path,'GET',true).status).toBe(404);expect(request(app,'/api/v1/holdings/acme/'+app,'POST',true).status).toBe(404);expect(request(app,'/choose-work-role','GET',true).status).toBe(404);
  for(const other of [app==='pos'?'pms':'pos','finance','organization','iam','manage-erpx']){
   expect(request(app,'/holdings/acme/'+other+'/settings').status).toBe(404);expect(request(app,'/api/v1/holdings/acme/'+other,'POST').status).toBe(404);
  }
 }
 expect(request('pms','/api/v1/holdings/acme/hospitality/setup','POST').status).toBe(200);expect(request('pos','/api/v1/holdings/acme/hospitality/setup','POST').status).toBe(404);
});

function enableDevelopmentProducts() {
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-dev-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_ENVIRONMENT','local');
 vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');
 vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');
 vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
}

it('rejects cross-owner Office APIs before dispatch without redirects, cookies or forged workspace scope, and preserves native dependencies',()=>{
 enableDevelopmentProducts();vi.stubEnv('__NEXT_NO_MIDDLEWARE_URL_NORMALIZE','true');
 const request=(host:string,path:string,method='POST')=>proxy(new NextRequest('http://127.0.0.1:3100'+path,{method,headers:{host:`${host}-dev-erpx.jesadakorn.com`,'x-erpx-workspace-kind':'holding','x-erpx-branch-slug':'forged','x-erpx-department-slug':'forged'}}));
 for(const host of ['apps','finance','people','sales','supply','assets','projects','recruit','learn','support','service','legal','manufacturing','admin']){
  const other=host==='finance'?'people/payroll/runs':'finance/journals';
  for(const scope of ['', 'branches/main/','departments/team/','branches/main/departments/team/'])for(const method of ['GET','HEAD','POST','PATCH','DELETE','OPTIONS']){
   const response=request(host,`/api/v1/holdings/acme/${scope}${other}?tag=one&tag=two`,method);
   expect(response.status,`${host} ${method}`).toBe(404);
   for(const header of ['location','set-cookie','x-middleware-next','x-middleware-rewrite','x-middleware-request-x-erpx-workspace-kind'])expect(response.headers.get(header)).toBeNull();
   expect(response.headers.get('cache-control')).toBe('private, no-store');
  }
 }
 for(const [host,resource] of [['projects','finance/project-cost-allocations'],['apps','leave-requests/leave1/approve'],['recruit','people/hire-handoffs/consume'],['admin','pos/connection/oauth']]){
  const response=request(host,`/api/v1/holdings/acme/branches/main/departments/team/${resource}?tag=one&tag=two`);
  expect(response.status,host).toBe(200);
  expect(response.headers.get('location')).toBeNull();
  expect(response.headers.get('x-middleware-rewrite')).toBe(`http://127.0.0.1:3100/api/v1/holdings/acme/${resource}?tag=one&tag=two`);
  expect(response.headers.get('x-middleware-request-x-erpx-workspace-kind')).toBe('department');
  expect(response.headers.get('x-middleware-request-x-erpx-branch-slug')).toBe('main');
  expect(response.headers.get('x-middleware-request-x-erpx-department-slug')).toBe('team');
 }
});
it('retires every Console page, login, callback, asset and API method before rewrites or owner dispatch',async()=>{
 enableDevelopmentProducts();vi.stubEnv('ERPX_CONSOLE_RETIRED','enabled');
 const paths=['/','/login','/activate?token=private-token','/holdings/acme/support','/holdings/acme/branches/bangkok/departments/finance/finance/invoices?new=1','/api/auth/sign-in/email','/api/v1/holdings/acme/pos','/api/pos/stripe/webhook','/api/v1/stripe/webhook','/sso/callback?code=private-code','/_next/static/chunks/app.js','/_next/image?url=private-image','/vendor/file.js','/erpx-push-sw.js','/manifest.webmanifest','/api/health/','/api/ready/extra'];
 for(const path of paths)for(const method of ['GET','HEAD','POST','PUT','PATCH','DELETE','OPTIONS']){
  const response=proxy(new NextRequest('http://127.0.0.1:3100'+path,{method,headers:{host:'console-dev-erpx.jesadakorn.com','next-action':'old-action','x-erpx-workspace-kind':'holding'}}));
  expect(response.status).toBe(404);expect(response.headers.get('location')).toBeNull();
  expect(response.headers.get('x-middleware-next')).toBeNull();expect(response.headers.get('x-middleware-rewrite')).toBeNull();expect(response.headers.get('set-cookie')).toBeNull();
  expect(response.headers.get('cache-control')).toBe('private, no-store');expect(response.headers.get('referrer-policy')).toBe('no-referrer');
  const body=await response.text();expect(body).not.toMatch(/private-token|private-code|private-image/);
  if(method==='HEAD')expect(body).toBe('');else expect(body).toBe('Not Found\n');
 }
 const json=proxy(new NextRequest('http://127.0.0.1:3100/api/v1/holdings/acme/finance',{method:'POST',headers:{host:'console-dev-erpx.jesadakorn.com',accept:'application/json'}}));
 expect(json.headers.get('content-type')).toBe('text/plain; charset=utf-8');
 expect(await json.text()).toBe('Not Found\n');
});
it('preserves health and ready, rejects foreign hosts and cannot reopen retired Console through an SSO outage',async()=>{
 enableDevelopmentProducts();vi.stubEnv('ERPX_CONSOLE_RETIRED','enabled');
 const request=(path:string,host='console-dev-erpx.jesadakorn.com')=>proxy(new NextRequest('http://127.0.0.1:3100'+path,{headers:{host}}));
 for(const path of ['/api/health','/api/ready'])expect(request(path).headers.get('x-middleware-next')).toBe('1');
 for(const path of ['/api/health','/api/ready'])for(const method of ['POST','PUT','PATCH','DELETE','OPTIONS'])expect(proxy(new NextRequest('http://127.0.0.1:3100'+path,{method,headers:{host:'console-dev-erpx.jesadakorn.com'}})).status).toBe(404);
 for(const path of ['/api/health','/api/ready'])for(const method of ['GET','HEAD']){
  const health=new NextRequest('http://127.0.0.1:3217'+path+'?probe=read-only',{method,headers:{host:'console-dev-erpx.jesadakorn.com'}});
  const response=await accountProxy(health);expect(response.status).toBe(200);expect(response.headers.get('x-middleware-next')).toBe('1');expect(response.headers.get('x-erpx-app')).toBe('account');
  expect((await appProxy('finance')(health)).status).toBe(421);
 }
 for(const path of ['/api/health/','/api/ready/extra','/login','/api/auth/sign-in/email'])expect((await accountProxy(new NextRequest('http://127.0.0.1:3217'+path,{headers:{host:'console-dev-erpx.jesadakorn.com'}}))).status).toBe(421);
 for(const method of ['POST','PUT','PATCH','DELETE','OPTIONS'])expect((await accountProxy(new NextRequest('http://127.0.0.1:3217/api/health',{method,headers:{host:'console-dev-erpx.jesadakorn.com'}}))).status).toBe(421);

 expect(request('/','unknown.example').status).toBe(421);expect(request('/api/health','127.0.0.1:3100').status).toBe(200);
 expect(request('/','apps-dev-erpx.jesadakorn.com').status).toBe(200);
 for(const flag of ['ERPX_PRODUCT_ROUTING','ERPX_PRODUCT_SSO']){vi.stubEnv(flag,'disabled');expect(request('/login').status).toBe(404);vi.stubEnv(flag,'enabled');}
 for(const environment of ['staging','production']){vi.stubEnv('ERPX_ENVIRONMENT',environment);expect(request('/login').status).toBe(200);expect((await accountProxy(new NextRequest('http://127.0.0.1:3217/api/health',{headers:{host:'console-dev-erpx.jesadakorn.com'}}))).status).toBe(421);}
 vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_CONSOLE_RETIRED','disabled');expect(request('/login').status).toBe(200);
 for(const path of ['/_next/static/chunks/app.js','/_next/image?url=image','/vendor/file.js']){
  const response=request(path,'pos-dev-erpx.jesadakorn.com');expect(response.headers.get('cache-control')).toBeNull();expect(response.headers.get('x-middleware-next')).toBe('1');
 }
});
it('resolves marketing and account invitation entry on registry owners with scope and repeated filters intact',()=>{
 enableDevelopmentProducts();vi.stubEnv('ERPX_MARKETING_ORIGIN','https://dev-erpx.jesadakorn.com');
 const paths={apps:'/',account:'/activate',admin:'/holdings/acme/administration/organization',booking:'/book/acme',portal:'/customer-portal/acme','legal-portal':'/legal-portal/acme',forms:'/forms/acme/contact',pos:'/holdings/acme/pos',pms:'/holdings/acme/pms',finance:'/holdings/acme/finance/accounting/journals',people:'/holdings/acme/people-organization/people',sales:'/holdings/acme/customers-sales/sales',supply:'/holdings/acme/purchasing',assets:'/holdings/acme/services/assets',projects:'/holdings/acme/projects-routines',recruit:'/holdings/acme/people-organization/talent',learn:'/holdings/acme/knowledge/learning',support:'/holdings/acme/customers-sales/customers/service',service:'/holdings/acme/services/field-service',legal:'/holdings/acme/services/legal',manufacturing:'/holdings/acme/production'};
 for(const [owner,path] of Object.entries(paths)){
  const url=applicationUrl(path,'?tag=one&tag=two');expect(url.origin).toBe(`https://${owner}-dev-erpx.jesadakorn.com`);expect(url.searchParams.getAll('tag')).toEqual(['one','two']);
 }
 const url=applicationUrl('/holdings/acme/branches/bangkok/departments/payables/finance/accounting/journals','?q=open&record=original');
 expect(url.href).toBe('https://finance-dev-erpx.jesadakorn.com/holdings/acme/branches/bangkok/departments/payables/finance/accounting/journals?q=open&record=original');
 expect(applicationUrl('//foreign.example/path','?token=original').origin).toBe('https://apps-dev-erpx.jesadakorn.com');
 const response=proxy(new NextRequest('http://127.0.0.1:3100/book/acme?arrival=2026-10-01',{headers:{host:'dev-erpx.jesadakorn.com'}}));expect(response.headers.get('location')).toBe('https://booking-dev-erpx.jesadakorn.com/book/acme?arrival=2026-10-01');
 for(const path of ['/activate','/join','/api/v1/account-invitations'])expect(proxy(new NextRequest('http://127.0.0.1:3100'+path,{headers:{host:'account-dev-erpx.jesadakorn.com'}})).status).toBe(200);
 vi.stubEnv('ERPX_PRODUCT_ROUTING','disabled');expect(applicationUrl('/book/acme').href).toBe('https://console-dev-erpx.jesadakorn.com/book/acme');
});
it('routes the visible short public form to the canonical Forms document on its Holding host and rejects unknown hosts (P05-EXIT-NEXT-MAP T-59738ae6df4f)',()=>{
 const target={app:'forms',internalPath:'/forms/acme/contact',kind:'page'};
 for(const path of ['/forms/contact','/forms/acme/contact']){
  expect(parseHoldingRoute('acme',path)).toEqual(target);
  expect(holdingGatewayApp('acme.jesadakorn.com',path+'?reference=one&tag=a&tag=b')).toBe('forms');
  expect(proxy(new NextRequest('http://127.0.0.1:3100'+path,{headers:{host:'unknown.jesadakorn.com'}})).status).toBe(421);
 }
 for(const path of ['/forms/northstar/contact','/forms/contact/extra'])expect(parseHoldingRoute('acme',path)).toBeNull();
 expect(holdingGatewayApp('acme.jesadakorn.com','/forms/northstar/contact?reference=one')).toBeNull();
 expect(holdingGatewayApp('unknown.jesadakorn.com','/forms/contact?reference=one')).toBeNull();
});
it('validates the public marketing Survey.A:42 form id and rejects encoded delimiters and malformed escapes before any native call',async()=>{
 const pin=JSON.parse(readFileSync(new URL('../../../scripts/local/native-api-paths.json',import.meta.url),'utf8')) as {platform:{host:string;method:string;path:string}[]};
 const entry=pin.platform.find(x=>x.host==='forms-dev-erpx.jesadakorn.com'&&x.method==='GET'&&x.path==='/api/public/marketing/{holdingSlug}/{formId}')!;
 const env={ERPX_DEV_NATIVE_PATHS:`${entry.host}|${entry.method}|${entry.path}`};
 const valid='/api/public/marketing/acme/Survey.A:42';
 expect(marketingPublicRoute(valid)).toEqual({slug:'acme',formId:'Survey.A:42',query:false});
 expect(marketingPublicRoute('/api/public/marketing/acme/Survey%2EA%3A42')).toEqual({slug:'acme',formId:'Survey.A:42',query:false});
 expect(nativeApiPath(env,valid,entry.host,entry.method)).toBe(true);
 const callRoute=async(route:{slug:string;formId:string;query:boolean},method='GET')=>{
  let status=0,body='';
  await proxyNativeMarketingPublic({base:undefined,req:{method,headers:{}} as unknown as IncomingMessage,res:{writeHead:(s:number)=>{status=s;},end:(b?:string)=>{body=b??'';}} as unknown as ServerResponse,route,host:'acme.jesadakorn.com',arrivingOrigin:'https://forms-dev-erpx.jesadakorn.com',versioned:true});
  return {status,code:JSON.parse(body).error.code as string};
 };
 const call=async(path:string,method='GET')=>callRoute(marketingPublicRoute(path)!,method);
 expect(await call(valid)).toEqual({status:503,code:'MARKETING_PUBLIC_FORM_UNAVAILABLE'});
 for(const [bad,formId] of [['/api/public/marketing/acme/Survey%2fA%3A42','Survey/A:42'],['/api/public/marketing/acme/Survey%5cA%3A42','Survey\\A:42'],['/api/public/marketing/acme/Survey%zz','Survey%zz'],['/api/public/marketing/acme/Survey%2','Survey%2']] as const){
  expect(marketingPublicRoute(bad),bad).toEqual({slug:'acme',formId,query:false});
  expect(nativeApiPath(env,bad,entry.host,entry.method),bad).toBe(false);
  expect(await call(bad),bad).toEqual({status:422,code:'MARKETING_PUBLIC_FORM_INVALID'});
  expect(await call(bad,'POST'),bad).toEqual({status:422,code:'MARKETING_PUBLIC_SUBMISSION_INVALID'});
 }
 const invalid={slug:'acme',formId:'Survey/A:42',query:false};
 expect(await callRoute(invalid)).toEqual({status:422,code:'MARKETING_PUBLIC_FORM_INVALID'});
 expect(await callRoute(invalid,'POST')).toEqual({status:422,code:'MARKETING_PUBLIC_SUBMISSION_INVALID'});
});
it('replaces only known pending Console recovery destinations while retaining original single-use tokens',()=>{
 enableDevelopmentProducts();const legacy='https://console-dev-erpx.jesadakorn.com',account='https://account-dev-erpx.jesadakorn.com';
 const original=legacy+'/api/auth/reset-password/original-token?callbackURL='+encodeURIComponent(legacy+'/reset-password');
 const migrated=new URL(accountRecoveryDeliveryUrl(original));expect(migrated.origin).toBe(account);expect(migrated.pathname).toBe('/api/auth/reset-password/original-token');expect(migrated.searchParams.get('callbackURL')).toBe(account+'/reset-password');
 for(const value of ['https://foreign.example/reset-password?token=original',legacy+'/api/auth/callback/directory-original?code=original',account+'/reset-password?token=original'])expect(accountRecoveryDeliveryUrl(value)).toBe(value);
 expect(applicationOrigin('account','https://isolated.example.test')).toBe('https://isolated.example.test');
 vi.stubEnv('ERPX_PRODUCT_ROUTING','disabled');expect(accountRecoveryDeliveryUrl(original)).toBe(original);
});
it('returns POS provider setup through the actual Admin Company launch without carrying callback credentials',()=>{
 enableDevelopmentProducts();
 const href=new URL(adminCompanyHandoff('original-company','/holdings/acme/settings/stripe','https://pos-dev-erpx.jesadakorn.com'));
 expect(href.origin).toBe('https://admin-dev-erpx.jesadakorn.com');expect(href.pathname).toBe('/sso/start');
 const launch=new URL(href.searchParams.get('next')!,'https://admin-dev-erpx.jesadakorn.com');
 expect(launch.pathname).toBe('/admin/launch');expect(launch.searchParams.get('companyId')).toBe('original-company');expect(launch.searchParams.get('next')).toBe('/holdings/acme/administration/stripe');
 expect(adminCompanyHandoff('original-company','/holdings/acme/settings/stripe','https://isolated.example.test')).toBe('https://isolated.example.test/holdings/acme/administration/stripe');
});

it('redirects exact retained People account bookmarks through normal owner SSO without forwarding mutations',()=>{
 vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');
 const request=(path:string,method='GET')=>proxy(new NextRequest('http://127.0.0.1:3100'+path,{method,headers:{host:'people-dev-erpx.jesadakorn.com'}}));
 const base='/holdings/acme',query='subject=account-one&q=alex&filter=one&filter=two';
 for(const suffix of ['people-organization/people/users-access/users','people?view=users','iam/users']){
  const response=request(`${base}/${suffix}${suffix.includes('?')?'&':'?'}${query}`),location=new URL(response.headers.get('location')!);
  expect(response.status).toBe(307);expect(location.origin).toBe('https://admin-dev-erpx.jesadakorn.com');expect(location.pathname).toBe('/sso/start');
  const target=new URL(location.searchParams.get('next')!,'https://test.invalid');expect(target.pathname).toBe(base+'/administration/technology/resources/accounts');expect(target.searchParams.get('subject')).toBe('account-one');expect(target.searchParams.getAll('filter')).toEqual(['one','two']);
  expect(request(`${base}/${suffix}`, 'POST').headers.get('location')).toBeNull();
 }
 const team=request(`${base}/people-organization/people/users-access/teams?${query}`),target=new URL(team.headers.get('location')!);
 expect(target.origin).toBe('https://people-dev-erpx.jesadakorn.com');expect(target.pathname).toBe(base+'/people-organization/people/external/teams');expect(target.searchParams.get('subject')).toBe('account-one');
 expect(request(base+'/people-organization/people/unclassified').headers.get('location')).toBeNull();
 expect(request('/api/v1/holdings/acme/people/access').headers.get('location')).toBeNull();
});
it('keeps gateway native templates 1:1 with the pin slice for IAM leave executive commerce expenses invoicing calendar',()=>{
 const fam=(p:string):GwFamily|undefined=>p.startsWith('iam/')?'iam':p.startsWith('leave')?'leave':p.startsWith('executive')?'executive':p.startsWith('commerce/')&&p!=='commerce/fulfillments/{id}/invoice'?'commerce':p.startsWith('expenses')?'expenses':p.includes('invoice')?'invoicing':p.startsWith('calendar')?'calendar':undefined;
 const pin=JSON.parse(readFileSync(new URL('../../../scripts/local/native-api-paths.json',import.meta.url),'utf8')) as {holdingPaths:{method:string;path:string}[];holdingPrefixes:string[];platform:{host:string;method:string;path:string}[]};
 const expected=pin.holdingPaths.flatMap(r=>{const f=fam(r.path);return f?[{family:f,method:r.method,path:r.path}]:[];});
 expect(gwTemplates).toEqual(expected);
 expect(gwTemplates.length).toBe(158);
 for(const [family,want] of [['iam',27],['leave',11],['executive',24],['commerce',52],['expenses',20],['invoicing',14],['calendar',10]] as const)expect(gwCount(family)).toBe(want);
 expect(gwPrefixes.map(x=>x.prefix)).toEqual(pin.holdingPrefixes.filter(p=>fam(p)==='calendar'));
 expect(gwPlatform).toEqual(pin.platform.filter(r=>r.path.includes('executive')));
 expect(gwIsNative('POST','leave-requests/abc/approve')).toBe(true);
 expect(gwIsNative('DELETE','calendar/anything/deep')).toBe(true);
 expect(gwIsNative('GET','iam/directory-operations')).toBe(true);
 expect(gwIsNative('GET','iam/people-access')).toBe(true);
 expect(gwIsNative('POST','iam/directory-operations')).toBe(false);
 expect(gwIsNative('POST','iam/people-access')).toBe(false);
 expect(gwIsNative('DELETE','iam/people-access')).toBe(false);
 expect(gwIsNative('GET','leave-requests/abc/approve')).toBe(false);
 expect(gwIsNative('POST','leave-requests/%2e%2e/approve')).toBe(false);
 expect(gwIsNative('POST','leave-requests/%zz/approve')).toBe(false);
 expect(gwIsNative('DELETE','leave-requests')).toBe(false);
 expect(gwTemplateMatches('a/{id}/b','a/x%20y/b')).toBe(true);
 expect(gwTemplateMatches('a/{1bad}/b','a/x/b')).toBe(false);
 const expanded=gwExpand('acme.jesadakorn.com','acme');
 expect(expanded.length).toBe(173);
 expect(expanded[0]).toBe('acme.jesadakorn.com|/api/v1/holdings/acme/calendar');
 expect(expanded[expanded.length-1]).toBe('ezze-dev.jesadakorn.com|DELETE|/api/mcp/executive');
});
it('keeps R3 templates split pinned direct transport with the pin subset exact',()=>{
 const pin=JSON.parse(readFileSync(new URL('../../../scripts/local/native-api-paths.json',import.meta.url),'utf8')) as {holdingPaths:{method:string;path:string}[]};
 const key=(x:{method:string;path:string})=>`${x.method} ${x.path}`;
 const pinned=new Set(r3Pin.map(key));
 expect(r3Pin).toEqual(pin.holdingPaths.filter(r=>pinned.has(key(r))));
 expect(r3Pin.length).toBe(11);
 for(const x of [...r3Direct,...r3Transport])expect(pin.holdingPaths.some(r=>key(r)===key(x))).toBe(false);
 expect(r3Direct.length).toBe(2);expect(r3Transport.length).toBe(3);
 expect(r3PinIsNative('POST','people/payroll/runs/r1/approve')).toBe(true);
 expect(r3PinIsNative('GET','assistant')).toBe(true);
 expect(r3PinIsNative('POST','agent/workspace-read')).toBe(true);
 expect(r3PinIsNative('GET','agents')).toBe(false);
 expect(r3PinIsNative('GET','people/payroll/runs-page')).toBe(false);
 expect(r3PinIsNative('POST','people/payroll/runs/%2e%2e/approve')).toBe(false);
 expect(r3DirectIsNative('GET','agents')).toBe(true);
 expect(r3DirectIsNative('POST','agents')).toBe(true);
 expect(r3DirectIsNative('DELETE','agents')).toBe(false);
 expect(r3TransportIsNative('GET','people/payroll/runs-page')).toBe(true);
 expect(r3TransportIsNative('GET','people/payroll/work-rows')).toBe(true);
 expect(r3TransportIsNative('POST','people/payroll/groups/g1/schedule')).toBe(true);
 expect(r3TransportIsNative('POST','people/payroll/runs/r1/calculate')).toBe(false);
 const expanded=r3PinExpand('acme.jesadakorn.com','acme');
 expect(expanded.length).toBe(11);
 expect(expanded[0]).toBe('acme.jesadakorn.com|GET|/api/v1/holdings/acme/people/payroll/summary');
 expect(expanded[10]).toBe('acme.jesadakorn.com|POST|/api/v1/holdings/acme/agent/workspace-read');
});
it('admits only the exact native GET supplier-promise history and landed-cost reads on their Holding host',()=>{
 const pin=JSON.parse(readFileSync(new URL('../../../scripts/local/native-api-paths.json',import.meta.url),'utf8')) as {holdingPaths:{method:string;path:string}[];holdingPrefixes:string[]};
 const paths=['procurement/purchase-orders/{id}/supplier-promises','landed-costs/options/{id}','landed-costs/for-order/{id}'];
 for(const path of paths){
  expect(pin.holdingPaths.filter(r=>r.path===path)).toEqual([{method:'GET',path}]);
  expect(pin.holdingPrefixes.some(p=>path===p||path.startsWith(p+'/'))).toBe(false);
 }
 const env={ERPX_DEV_NATIVE_PATHS:paths.map(path=>`acme.jesadakorn.com|GET|/api/v1/holdings/acme/${path}`).join(',')};
 const valid=['/api/v1/holdings/acme/procurement/purchase-orders/order-1/supplier-promises','/api/v1/holdings/acme/landed-costs/options/receipt-1','/api/v1/holdings/acme/landed-costs/for-order/order-1'];
 for(const url of valid){
  expect(nativeApiPath(env,url,'acme.jesadakorn.com','GET'),url).toBe(true);
  expect(nativeApiPath(env,url+'?view=all','acme.jesadakorn.com','GET'),url).toBe(true);
  for(const method of ['POST','PUT','PATCH','DELETE'])expect(nativeApiPath(env,url,'acme.jesadakorn.com',method),`${method} ${url}`).toBe(false);
  expect(nativeApiPath(env,url,'northstar.jesadakorn.com','GET'),url).toBe(false);
  expect(nativeApiPath(env,url,undefined,'GET'),url).toBe(false);
 }
 for(const url of [
  '/api/v1/holdings/acme/procurement/purchase-orders/order-1',
  '/api/v1/holdings/acme/procurement/purchase-orders/order-1/supplier-promises/extra',
  '/api/v1/holdings/acme/procurement/purchase-orders//supplier-promises',
  '/api/v1/holdings/acme/procurement/purchase-orders/order-1/promises',
  '/api/v1/holdings/acme/procurement/purchase-orders/%2e%2e/supplier-promises',
  '/api/v1/holdings/acme/procurement/purchase-orders/%zz/supplier-promises',
  '/api/v1/holdings/acme/landed-costs/options',
  '/api/v1/holdings/acme/landed-costs/options/receipt-1/extra',
  '/api/v1/holdings/acme/landed-costs/options/receipt%2F1',
  '/api/v1/holdings/acme/landed-costs/options/%2e%2e',
  '/api/v1/holdings/acme/landed-costs/option/receipt-1',
  '/api/v1/holdings/acme/landed-costs/for-order',
  '/api/v1/holdings/acme/landed-costs/for-order/order-1/extra',
  '/api/v1/holdings/acme/landed-costs/for-order/order%2F1',
  '/api/v1/holdings/acme/landed-costs/for-orders/order-1',
  '/api/v1/holdings/northstar/landed-costs/options/receipt-1',
 ])expect(nativeApiPath(env,url,'acme.jesadakorn.com','GET'),url).toBe(false);
});
it('admits only the exact author46 supplementary-menu and workspace-publication routes on the local acme browser host',()=>{
 const pin=JSON.parse(readFileSync(new URL('../../../scripts/local/native-api-paths.json',import.meta.url),'utf8')) as {holdingPaths:{method:string;path:string}[];holdingPrefixes:string[]};
 const expected=[
  ['GET','agent/supplementary-menus/published'],
  ['GET','agent/supplementary-menus/{id}/published'],
  ['POST','agent/supplementary-menus/publish-initial'],
  ['POST','agent/supplementary-menus/publish'],
  ['POST','agent/supplementary-menus/generate'],
  ['GET','agent/supplementary-menus/{id}/published/workspace'],
  ['GET','agent/supplementary-menus/{id}/pending-review'],
  ['POST','agent/supplementary-menus/{id}/pending-review/decisions'],
  ['GET','agent/supplementary-menus/{id}/assessments'],
  ['POST','agent/supplementary-menus/{id}/permission-impact'],
  ['POST','agent/supplementary-menus/{id}/disable'],
  ['POST','agent/supplementary-menus/{id}/uninstall'],
  ['GET','agent/supplementary-menus/{id}/submissions'],
  ['POST','agent/supplementary-menus/{id}/submissions'],
  ['GET','agent/supplementary-menus/{id}/submissions/export'],
  ['POST','agent/supplementary-menus/{id}/submissions/{submissionId}'],
  ['POST','workspaces/{id}/publications'],
 ] as const;
 const key=(x:{method:string;path:string})=>`${x.method} ${x.path}`;
 const actual=pin.holdingPaths.filter(r=>r.path.startsWith('agent/supplementary-menus')||r.path==='workspaces/{id}/publications');
 expect(actual.map(key).sort(),actual.map(key).join(',')).toEqual(expected.map(([m,p])=>`${m} ${p}`).sort());
 for(const [method,path] of expected)expect(pin.holdingPrefixes.some(p=>path===p||path.startsWith(p+'/')),`${method} ${path}`).toBe(false);
 const expanded=expandNativeApiPaths(loadNativeApiPaths(fileURLToPath(new URL('../../../scripts/local/native-api-paths.json',import.meta.url))),[{hostname:'acme.jesadakorn.com',holdingSlug:'acme'}]);
 expect(expanded.paths).toContain('acme.jesadakorn.com|POST|/api/v1/holdings/acme/agent/supplementary-menus/publish-initial');
 expect(expanded.paths).toContain('|POST|/api/v1/holdings/acme/workspaces/');
 expect(expanded.paths).not.toContain('/holdings/northstar/agent/supplementary-menus/publish-initial');
 const env={ERPX_DEV_NATIVE_PATHS:expanded.paths},host='acme.jesadakorn.com',base='/api/v1/holdings/acme';
 const valid:[string,string][]=[
  ['POST',`${base}/agent/supplementary-menus/publish-initial`],
  ['POST',`${base}/agent/supplementary-menus/publish`],
  ['POST',`${base}/agent/supplementary-menus/generate`],
  ['GET',`${base}/agent/supplementary-menus/published`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/published`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/published/workspace`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/pending-review`],
  ['POST',`${base}/agent/supplementary-menus/menu-1/pending-review/decisions`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/assessments`],
  ['POST',`${base}/agent/supplementary-menus/menu-1/permission-impact`],
  ['POST',`${base}/agent/supplementary-menus/menu-1/disable`],
  ['POST',`${base}/agent/supplementary-menus/menu-1/uninstall`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/submissions`],
  ['POST',`${base}/agent/supplementary-menus/menu-1/submissions`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/submissions/export`],
  ['POST',`${base}/agent/supplementary-menus/menu-1/submissions/7`],
  ['POST',`${base}/workspaces/ws-1/publications`],
 ];
 const admitted=new Set(valid.map(([m,u])=>`${m} ${u}`));
 for(const [method,url] of valid){
  expect(nativeApiPath(env,url,host,method),`${method} ${url}`).toBe(true);
  expect(nativeApiPath(env,url+'?view=all',host,method),`${method} ${url}?view=all`).toBe(true);
  expect(nativeApiPath(env,url,'northstar.jesadakorn.com',method),`wrong host ${method} ${url}`).toBe(false);
  expect(nativeApiPath(env,url,undefined,method),`no host ${method} ${url}`).toBe(false);
  expect(nativeApiPath(env,url.replace('/holdings/acme/','/holdings/northstar/'),host,method),`wrong slug ${method} ${url}`).toBe(false);
  for(const other of ['GET','POST','PUT','PATCH','DELETE']){
   if(admitted.has(`${other} ${url}`))continue;
   if(other==='POST'&&url.endsWith('/submissions/export'))continue;
   expect(nativeApiPath(env,url,host,other),`${other} ${url}`).toBe(false);
  }
 }
 for(const [method,url] of [
  ['GET',`${base}/agent/supplementary-menus`],
  ['POST',`${base}/agent/supplementary-menus`],
  ['POST',`${base}/agent/supplementary-menus/publish-initial/extra`],
  ['GET',`${base}/agent/supplementary-menus/publish`],
  ['POST',`${base}/agent/supplementary-menus/published`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/published/extra`],
  ['POST',`${base}/agent/supplementary-menus/menu-1/published/workspace`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/unknown`],
  ['GET',`${base}/agent/supplementary-menus//published`],
  ['POST',`${base}/agent/supplementary-menus/menu-1/submissions/7/extra`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/submissions/`],
  ['GET',`${base}/agent/supplementary-menus/menu-1/submissions/7`],
  ['GET',`${base}/agent/supplementary-menus/%2e%2e/published`],
  ['GET',`${base}/agent/supplementary-menus/%zz/published`],
  ['GET',`${base}/agent/supplementary-menus/menu%2F1/published`],
  ['GET',`${base}/agent/supplementary-menu/menu-1/published`],
  ['GET',`${base}/agent/supplementary-menus-extra/menu-1/published`],
  ['POST',`${base}/workspaces/ws-1`],
  ['GET',`${base}/workspaces/ws-1/publications`],
  ['POST',`${base}/workspaces/ws-1/publications/extra`],
  ['POST',`${base}/workspaces//publications`],
 ] as [string,string][])expect(nativeApiPath(env,url,host,method),`${method} ${url}`).toBe(false);
});
