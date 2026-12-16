import {createServer,type Server} from 'node:http';
import type {AddressInfo} from 'node:net';
import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
import {NextRequest,NextResponse} from 'next/server';
const fixture=vi.hoisted(()=>({bindings:0,queries:[] as string[][]}));
vi.mock('@erpx/platform-runtime-server/public/runtime',()=>({holdingBindingBySlug:async(slug:string)=>{
 fixture.bindings++;
 return slug==='acme'?{id:'h001'}:{id:'foreign'};
}}));
import {prepareHoldingRequest} from '../../../platform/workplace/src/holding-proxy';
const request=(path:string,host='acme.jesadakorn.com')=>new NextRequest(`https://${host}${path}`,{headers:{host,'x-erpx-route-company':'spoofed','x-erpx-front-company':'spoofed'}});
let server:Server|undefined;
beforeEach(async()=>{
 fixture.bindings=0;fixture.queries=[];
 server=createServer((incoming,outgoing)=>{
  const url=new URL(incoming.url??'/',`http://${incoming.headers.host??'127.0.0.1'}`);
  fixture.queries.push([...url.searchParams].map(([key,value])=>`${key}=${value}`));
  if(url.searchParams.get('company')==='foreign'){outgoing.statusCode=404;outgoing.end();return;}
  outgoing.setHeader('content-type','application/json');
  outgoing.end(JSON.stringify({data:{companySlug:'company',branchSlug:url.searchParams.get('branch'),departmentSlug:url.searchParams.get('department')}}));
 });
 await new Promise<void>((resolve,reject)=>{server!.once('error',reject);server!.listen(0,'127.0.0.1',resolve);});
 const address=server.address() as AddressInfo;
 vi.stubEnv('ERPX_DEV_NATIVE_API',`http://127.0.0.1:${address.port}`);
 vi.stubEnv('ERPX_HOLDING_ADDRESS_API',`http://127.0.0.1:${address.port}`);
 vi.stubEnv('ERPX_HOLDING_ROUTING','enabled');vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_APP_ID','service');vi.stubEnv('ERPX_COMPANY_ADDRESS_ROUTING','disabled');
});
afterEach(async()=>{vi.unstubAllEnvs();if(server)await new Promise<void>(resolve=>server!.close(()=>resolve()));server=undefined;});
describe('actual Holding entry resolution',()=>{
 it('serves only exact app static assets without looking up the Holding binding',async()=>{
  fixture.bindings=0;
  const path='/__erpx/service/_next/static/chunks/workspace.js';
  for(const method of ['GET','HEAD']){
   const result=await prepareHoldingRequest(new NextRequest(`https://acme.jesadakorn.com${path}`,{method,headers:{host:'acme.jesadakorn.com'}}));
   expect((result as NextResponse).headers.get('x-middleware-next')).toBe('1');
  }
  expect((await prepareHoldingRequest(request(path.replace('/service/','/sales/'))) as NextResponse).status).toBe(404);
  expect(await prepareHoldingRequest(request(path,'foreign.example.test'))).toBeNull();
  expect(fixture.bindings).toBe(0);
  await prepareHoldingRequest(request('/__erpx/service/_next/data/build/workspace.json'));
  expect(fixture.bindings).toBe(1);
 });
 it('resolves explicit Company through the native address query and forwards the Service owner landing',async()=>{const result=await prepareHoldingRequest(request('/service?company=company'));expect(result).toBeInstanceOf(NextRequest);const forwarded=result as NextRequest;expect(forwarded.nextUrl.pathname).toBe('/holdings/acme/services/field-service');expect(forwarded.nextUrl.searchParams.get('company')).toBe('company');expect(forwarded.headers.get('x-erpx-route-company')).toBe('company');expect(forwarded.headers.get('x-erpx-front-company')).toBe('company');expect(fixture.queries).toEqual([['company=company']]);});
 it('passes an explicit Company ID to the same resolver and uses its canonical slug',async()=>{const result=await prepareHoldingRequest(request('/service?company=company-id'));expect((result as NextRequest).nextUrl.pathname).toBe('/holdings/acme/services/field-service');expect((result as NextRequest).headers.get('x-erpx-route-company')).toBe('company');expect(fixture.queries).toEqual([['company=company-id']]);});
 it('keeps the chooser without a Company and rejects an unknown Company',async()=>{const chooser=await prepareHoldingRequest(request('/service'));expect((chooser as NextRequest).nextUrl.pathname).toBe('/product-entry');expect(fixture.queries).toEqual([]);const denied=await prepareHoldingRequest(request('/service?company=foreign'));expect(denied).toBeInstanceOf(NextResponse);expect((denied as NextResponse).status).toBe(404);expect(fixture.queries).toEqual([['company=foreign']]);});
 it('retains exact app, Holding host and branch/Company checks',async()=>{expect((await prepareHoldingRequest(request('/finance?company=company')) as NextResponse).status).toBe(404);expect(await prepareHoldingRequest(request('/service?company=company','foreign.example.test'))).toBeNull();const branch=await prepareHoldingRequest(request('/bangkok/service?company=company'));expect((branch as NextRequest).nextUrl.pathname).toBe('/holdings/acme/branches/bangkok/services/field-service');expect(fixture.queries.at(-1)).toEqual(['company=company','branch=bangkok']);const mismatch=await prepareHoldingRequest(request('/bangkok/service?company=foreign'));expect((mismatch as NextResponse).status).toBe(404);});
 it('retains department and Company lineage resolution',async()=>{const result=await prepareHoldingRequest(request('/bangkok/accounting/service?company=company'));expect((result as NextRequest).nextUrl.pathname).toBe('/holdings/acme/branches/bangkok/departments/accounting/services/field-service');expect(fixture.queries).toEqual([['company=company','branch=bangkok','department=accounting']]);});
 it('uses the declared Finance landing for the same explicit Company selection',async()=>{vi.stubEnv('ERPX_APP_ID','finance');const result=await prepareHoldingRequest(request('/finance?company=company'));expect((result as NextRequest).nextUrl.pathname).toBe('/holdings/acme/finance/documents');expect(fixture.queries).toEqual([['company=company']]);});
 it('forwards the canonical Admin owner path without redirecting to itself',async()=>{vi.stubEnv('ERPX_APP_ID','admin');const result=await prepareHoldingRequest(request('/holdings/acme/administration/brand/identity?company=company'));expect(result).toBeInstanceOf(NextRequest);const forwarded=result as NextRequest;expect(forwarded.nextUrl.pathname).toBe('/holdings/acme/administration/brand/identity');expect(forwarded.nextUrl.searchParams.get('company')).toBe('company');expect(fixture.queries).toEqual([['company=company']]);});
});
