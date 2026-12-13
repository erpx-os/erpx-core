import {describe,it,expect,vi} from 'vitest';
import {createServer} from 'node:http';
import type {AddressInfo} from 'node:net';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {createNativeEdge,nativeEdgeConfig} from '../../../platform/workplace/src/lib/native-edge';

const ctx=(overrides:Record<string,unknown>={}):WorkContext=>({holdingSlug:'acme',holdingId:'h1',companyId:'c1',assignmentId:'a1',authority:{revision:7,assignmentVersion:3},scope:{kind:'holding'},...overrides} as unknown as WorkContext);
const raw=(overrides:Record<string,unknown>={})=>JSON.stringify({privateBaseUrl:'http://127.0.0.1:44817',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h1'}],...overrides});
const req=(headers:Record<string,string>={})=>new Request('https://acme.example.com/api/v1/holdings/acme/things',{headers:{host:'acme.example.com',cookie:'session=one',...headers}});
const reply=(body:unknown,status=200,contentType='application/json')=>({status,headers:new Headers({'content-type':contentType}),body:typeof body==='string'?new TextEncoder().encode(body):new TextEncoder().encode(JSON.stringify(body))});
const edge=(transport:ReturnType<typeof vi.fn>)=>createNativeEdge(raw(),transport as never);

describe('native edge config',()=>{
 it('accepts the exact loopback/Holding shape',()=>{
  expect(nativeEdgeConfig(raw())).toMatchObject({privateBaseUrl:'http://127.0.0.1:44817',timeoutMs:1000});
  expect(nativeEdgeConfig(raw({privateBaseUrl:'http://[::1]:44817'})).privateBaseUrl).toBe('http://[::1]:44817');
  expect(nativeEdgeConfig(raw({privateBaseUrl:'http://127.0.0.1:3101',production:true})).production).toBe(true);
 });
 it('rejects non-loopback, reserved, credentialed and pathed bases before any socket',()=>{
  for(const bad of [
   raw({privateBaseUrl:'https://127.0.0.1:44817'}),
   raw({privateBaseUrl:'http://192.168.1.9:44817'}),
   raw({privateBaseUrl:'http://127.0.0.1:3100'}),
   raw({privateBaseUrl:'http://127.0.0.1:3101'}),
   raw({privateBaseUrl:'http://127.0.0.1:3250'}),
   raw({privateBaseUrl:'http://user:pass@127.0.0.1:44817'}),
   raw({privateBaseUrl:'http://127.0.0.1:44817/'}),
   raw({privateBaseUrl:'http://127.0.0.1:44817/api'}),
   raw({privateBaseUrl:'http://127.0.0.1'}),
   raw({timeoutMs:249}),raw({timeoutMs:30001}),raw({holdings:[]}),
   raw({extra:true}),
   raw({holdings:[{origin:'http://acme.example.com',holdingSlug:'acme',holdingId:'h1'}]}),
   raw({holdings:[{origin:'https://acme.example.com:8443',holdingSlug:'acme',holdingId:'h1'}]}),
    raw({holdings:[{origin:'https://acme.example.com/api',holdingSlug:'acme',holdingId:'h1'}]}),
   raw({holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h1',extra:1}]}),
   raw({holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h1'},{origin:'https://other.example.com',holdingSlug:'acme',holdingId:'h2'}]}),
   raw({holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h1'},{origin:'https://acme.example.com',holdingSlug:'other',holdingId:'h2'}]}),
   raw({holdings:[{origin:'https://127.0.0.1',holdingSlug:'acme',holdingId:'h1'}]}),
   raw({holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h1'},{origin:'https://other.example.com',holdingSlug:'other',holdingId:'h1'}]}),
  ])expect(()=>nativeEdgeConfig(bad)).toThrowError(expect.objectContaining({status:503,code:'NATIVE_EDGE_CONFIGURATION_INVALID'}));
 });
 it('rejects non-string configuration with the typed configuration error',()=>{
  for(const bad of [undefined,null,42] as never[])expect(()=>nativeEdgeConfig(bad)).toThrowError(expect.objectContaining({status:503,code:'NATIVE_EDGE_CONFIGURATION_INVALID'}));
 });
});

describe('native edge forwarding',()=>{
 it('sets captured context on the exact Holding Host and passes JSON through',async()=>{
  const transport=vi.fn().mockResolvedValue(reply({data:{id:'t1'}},201));
  const response=await edge(transport)(req(),ctx(),{path:'/api/v1/holdings/acme/things',method:'POST',body:new TextEncoder().encode('{"name":"x"}'),contentType:'application/json',idempotencyKey:'key-1'});
  expect(response.status).toBe(201);expect(await response.json()).toEqual({data:{id:'t1'}});
  expect(response.headers.get('cache-control')).toBe('private, no-store');
  const [url,method,headers,body]=transport.mock.calls[0] as [URL,string,Headers,Uint8Array];
  expect(url.href).toBe('http://127.0.0.1:44817/api/v1/holdings/acme/things');expect(method).toBe('POST');
  expect(headers.get('host')).toBe('acme.example.com');expect(headers.get('cookie')).toBe('session=one');
  expect(headers.get('x-erpx-context-company')).toBe('c1');expect(headers.get('x-erpx-context-assignment')).toBe('a1');
  expect(headers.get('x-erpx-context-revision')).toBe('7');expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(headers.get('idempotency-key')).toBe('key-1');expect(headers.get('content-type')).toBe('application/json');
  expect(new TextDecoder().decode(body)).toBe('{"name":"x"}');
  expect(headers.has('authorization')).toBe(false);expect(headers.has('x-erpx-workspace-branch')).toBe(false);
 });
 it('accepts matching rendered context, preserves Origin, and maps department scope',async()=>{
  const transport=vi.fn().mockResolvedValue(reply({data:[]}));
  const dept=ctx({scope:{kind:'department',branchSlug:'hq',departmentSlug:'people'}});
  await edge(transport)(req({origin:'https://acme.example.com','x-erpx-context-company':'c1','x-erpx-context-revision':'7'}),dept,{path:'/api/v1/holdings/acme/things'});
  const headers=transport.mock.calls[0][2] as Headers;
  expect(headers.get('origin')).toBe('https://acme.example.com');
  expect(headers.get('x-erpx-workspace-branch')).toBe('hq');expect(headers.get('x-erpx-workspace-department')).toBe('people');
 });
 it('fails closed before transport for stale context, wrong Host/Origin and unknown Holding',async()=>{
  const transport=vi.fn();
  await expect(edge(transport)(req({'x-erpx-context-company':'foreign'}),ctx(),{path:'/x'})).rejects.toMatchObject({status:409,code:'WORK_CONTEXT_CHANGED'});
  await expect(edge(transport)(req({host:'evil.example.com'}),ctx(),{path:'/x'})).rejects.toMatchObject({status:403,code:'NATIVE_EDGE_AUTHORITY_INVALID'});
  await expect(edge(transport)(req(),ctx({holdingId:'h2'}),{path:'/x'})).rejects.toMatchObject({status:403});
  await expect(edge(transport)(req({origin:'https://evil.example.com'}),ctx(),{path:'/x'})).rejects.toMatchObject({status:403});
  await expect(edge(transport)(req(),ctx({holdingSlug:'northstar'}),{path:'/x'})).rejects.toMatchObject({status:503,code:'NATIVE_EDGE_NOT_CONFIGURED'});
  await expect(edge(transport)(req(),ctx({authority:undefined}),{path:'/x'})).rejects.toMatchObject({status:403});
  expect(transport).not.toHaveBeenCalled();
 });
 it('rejects unsafe paths, bodied GET and oversized body without transport',async()=>{
  const transport=vi.fn();
  for(const path of ['https://evil.example.com/x','//evil.example.com/x','/x y','relative','/x\\y','','/x#frag','/api/v1/holdings/acme/../secret','/a/%2e%2e/secret','/a/./b'])await expect(edge(transport)(req(),ctx(),{path})).rejects.toMatchObject({status:422});
  await expect(edge(transport)(req(),ctx(),{path:'/x',body:new TextEncoder().encode('{}')})).rejects.toMatchObject({status:422});
  await expect(edge(transport)(req(),ctx(),{path:'/x',method:'POST',body:new Uint8Array(2*1024*1024+1)})).rejects.toMatchObject({status:413,code:'NATIVE_EDGE_BODY_LIMIT'});
  await expect(edge(transport)(req({'cookie':'x'.repeat(8193)}),ctx(),{path:'/x'})).rejects.toMatchObject({status:503,code:'NATIVE_EDGE_HEADER_LIMIT'});
  expect(transport).not.toHaveBeenCalled();
 });
 it('passes valid native errors through and fails closed on redirects, bad JSON and transport failure',async()=>{
  const transport=vi.fn().mockResolvedValueOnce(reply({error:{code:'NOT_FOUND',message:'Nope.'}},404));
  const notFound=await edge(transport)(req(),ctx(),{path:'/x'});
  expect(notFound.status).toBe(404);expect(await notFound.json()).toEqual({error:{code:'NOT_FOUND',message:'Nope.'}});
  for(const bad of [
   reply({error:{code:'X'}},400),
   reply('',302),
   reply('not json',200),
   reply({data:1},200,'text/plain'),
  ]){transport.mockResolvedValueOnce(bad);await expect(edge(transport)(req(),ctx(),{path:'/x'})).rejects.toMatchObject({status:503,code:'NATIVE_EDGE_RESPONSE_INVALID'});}
  transport.mockRejectedValueOnce(Error('down'));
  await expect(edge(transport)(req(),ctx(),{path:'/x'})).rejects.toMatchObject({status:503,code:'NATIVE_EDGE_UNAVAILABLE'});
 });
 it('passes an empty 204 through without a body',async()=>{
  const transport=vi.fn().mockResolvedValue({status:204,headers:new Headers(),body:new Uint8Array()});
  const response=await edge(transport)(req(),ctx(),{path:'/x',method:'DELETE'});
  expect(response.status).toBe(204);expect(await response.text()).toBe('');
 });
 it('passes an empty 205 through without a body',async()=>{
  const transport=vi.fn().mockResolvedValue({status:205,headers:new Headers(),body:new Uint8Array()});
  const response=await edge(transport)(req(),ctx(),{path:'/x',method:'POST'});
  expect(response.status).toBe(205);expect(await response.text()).toBe('');
 });
 it('fails closed on null-body statuses with a body and out-of-range statuses',async()=>{
  const transport=vi.fn();
  for(const bad of [
   reply({data:1},204),
   reply({data:1},205),
   reply({data:1},999),
   reply({data:1},199),
   {status:204,headers:new Headers({'content-type':'application/json'}),body:undefined},
  ]){transport.mockResolvedValueOnce(bad);await expect(edge(transport)(req(),ctx(),{path:'/x'})).rejects.toMatchObject({status:503,code:'NATIVE_EDGE_RESPONSE_INVALID'});}
 });
 it('rejects invalid caller content-type and idempotency keys before transport',async()=>{
  const transport=vi.fn();
  const body=new TextEncoder().encode('{}');
  for(const contentType of ['application/json\r\nx: y','application/json\x7f','x'.repeat(8193)])await expect(edge(transport)(req(),ctx(),{path:'/x',method:'POST',body,contentType})).rejects.toMatchObject({status:422,code:'NATIVE_EDGE_REQUEST_INVALID'});
  await expect(edge(transport)(req(),ctx(),{path:'/x',method:'POST',body,contentType:'application/json',idempotencyKey:'key\x7f'})).rejects.toMatchObject({status:422,code:'NATIVE_EDGE_REQUEST_INVALID'});
  expect(transport).not.toHaveBeenCalled();
 });
 it('fails closed before transport for malformed authenticated context',async()=>{
  const transport=vi.fn();
  for(const actor of [
   ctx({companyId:'c1\r\nx-evil: 1'}),ctx({companyId:'cπ'}),ctx({assignmentId:''}),
   ctx({authority:{revision:Number.NaN,assignmentVersion:3}}),ctx({authority:{revision:7,assignmentVersion:undefined}}),
   ctx({authority:{revision:-1,assignmentVersion:3}}),ctx({scope:undefined}),ctx({scope:{kind:'platform'}}),
   ctx({scope:{kind:'branch',branchSlug:'hq\r\nx-evil: 1'}}),ctx({scope:{kind:'department',branchSlug:'hq',departmentSlug:'people🏢'}}),
  ])await expect(edge(transport)(req(),actor,{path:'/x'})).rejects.toMatchObject({status:403,code:'NATIVE_EDGE_AUTHORITY_INVALID'});
  expect(transport).not.toHaveBeenCalled();
 });
 it('rejects an oversized reply even when the transport ignores its limit',async()=>{
  const transport=vi.fn().mockResolvedValue(reply({data:'x'.repeat(2*1024*1024)}));
  await expect(edge(transport)(req(),ctx(),{path:'/x'})).rejects.toMatchObject({status:503,code:'NATIVE_EDGE_RESPONSE_INVALID'});
 });
 it('passes valid JSON bytes through without reserialization',async()=>{
  const transport=vi.fn().mockResolvedValue(reply('{"data":{"n":9007199254740993,"f":1.0,"e":1e2}}',200,'Application/JSON; charset=utf-8'));
  const response=await edge(transport)(req(),ctx(),{path:'/x'});
  expect(response.status).toBe(200);expect(await response.text()).toBe('{"data":{"n":9007199254740993,"f":1.0,"e":1e2}}');
  expect(response.headers.get('content-type')).toBe('application/json');
 });
 it('passes HEAD statuses through without a body, including errors',async()=>{
  const transport=vi.fn().mockResolvedValueOnce({status:404,headers:new Headers(),body:new Uint8Array()}).mockResolvedValueOnce(reply({data:{ok:true}}));
  const missing=await edge(transport)(req(),ctx(),{path:'/x',method:'HEAD'});
  expect(missing.status).toBe(404);expect(await missing.text()).toBe('');
  const present=await edge(transport)(req(),ctx(),{path:'/x',method:'HEAD'});
  expect(present.status).toBe(200);expect(await present.text()).toBe('');
 });
 it('omits the department header when the scope carries no department slug',async()=>{
  const transport=vi.fn().mockResolvedValue(reply({data:[]}));
  await edge(transport)(req(),ctx({scope:{kind:'department',branchSlug:'hq'}}),{path:'/x'});
  const headers=transport.mock.calls[0][2] as Headers;
  expect(headers.get('x-erpx-workspace-branch')).toBe('hq');expect(headers.has('x-erpx-workspace-department')).toBe(false);
 });
 it('preserves the exact Holding Host over a real loopback socket',async()=>{
  const seen:{host?:string;company?:string;body:string}={body:''};
  const server=createServer((request,response)=>{
   const chunks:Buffer[]=[];request.on('data',(c:Buffer)=>chunks.push(c));
   request.on('end',()=>{seen.host=request.headers.host;seen.company=request.headers['x-erpx-context-company'] as string;seen.body=Buffer.concat(chunks).toString();
    response.writeHead(200,{'content-type':'application/json'});response.end('{"data":{"ok":true}}');});
  });
  await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));
  try{
   const port=(server.address() as AddressInfo).port;
   const local=createNativeEdge(JSON.stringify({privateBaseUrl:`http://127.0.0.1:${port}`,timeoutMs:5000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h1'}]}));
   const response=await local(req(),ctx(),{path:'/api/v1/holdings/acme/things',method:'POST',body:new TextEncoder().encode('{"a":1}'),contentType:'application/json'});
   expect(response.status).toBe(200);expect(await response.json()).toEqual({data:{ok:true}});
   expect(seen).toEqual({host:'acme.example.com',company:'c1',body:'{"a":1}'});
  }finally{await new Promise(resolve=>server.close(resolve));}
 });
});
