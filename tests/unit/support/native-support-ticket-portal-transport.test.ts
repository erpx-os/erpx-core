import {describe,it,expect,vi} from 'vitest';
vi.mock('server-only',()=>({}));
import {createNativeSupportTicketPortal} from '../../../modules/support/ui/src/adapters/server/native-support-ticket-portal';

const config=(overrides:Record<string,unknown>={})=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44991',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  ...overrides,
});
const headers=()=>new Headers({
  host:'acme.example.com',
  cookie:'__Host-erpx-product=session',
  origin:'https://acme.example.com',
  'x-erpx-context-company':'company',
  'x-erpx-context-assignment':'assignment',
  'x-erpx-context-revision':'7',
  'x-erpx-context-assignment-version':'3',
  'x-erpx-workspace-branch':'bangkok',
  'x-erpx-workspace-department':'support',
});
const ok=(data:unknown,status=200)=>new Response(JSON.stringify({data}),{status,headers:{'content-type':'application/json'}});
const view={companyId:'company',schemaAvailable:true,available:true,contextKey:'a'.repeat(64),canPrepare:true,ticket:{id:'ticket-1'},bindings:[]};

describe('native Support ticket-portal transport',()=>{
 it('reads the workspace through the exact ticket-portal GET with the original forwarded context',async()=>{
  const transport=vi.fn().mockResolvedValue(ok(view));
  const portal=createNativeSupportTicketPortal(config(),transport);
  await expect(portal.workspace(headers(),'acme','?ticketId=ticket-1')).resolves.toEqual(view);
  const [url,method,out,body]=transport.mock.calls[0];
  expect(url.toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/support/ticket-portal?ticketId=ticket-1');
  expect(method).toBe('GET');
  expect(body).toBeUndefined();
  expect(out.get('cookie')).toBe('__Host-erpx-product=session');
  expect(out.get('x-erpx-context-company')).toBe('company');
  expect(out.get('x-erpx-context-assignment')).toBe('assignment');
  expect(out.get('x-erpx-context-revision')).toBe('7');
  expect(out.get('x-erpx-context-assignment-version')).toBe('3');
  expect(out.get('x-erpx-workspace-branch')).toBe('bangkok');
  expect(out.get('x-erpx-workspace-department')).toBe('support');
  expect(out.get('origin')).toBe('https://acme.example.com');
  expect(out.get('idempotency-key')).toBeNull();
 });

 it('encodes the binding selector on the binding GET',async()=>{
  const transport=vi.fn().mockResolvedValue(ok(view));
  const portal=createNativeSupportTicketPortal(config(),transport);
  await portal.binding(headers(),'acme','binding/1');
  const [url,method]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/support/ticket-portal/binding%2F1');
 });

 it('posts prepare, decisions and responses with the Idempotency-Key and unchanged body',async()=>{
  const transport=vi.fn()
    .mockResolvedValueOnce(ok({id:'support-portal-key-1',status:'draft',version:1},201))
    .mockResolvedValueOnce(ok({id:'binding-1',status:'approved',version:2}))
    .mockResolvedValueOnce(ok({id:'support-portal-response-key-1',bindingId:'binding-1',version:1,status:'published',message:'Published',publishedAt:1}));
  const portal=createNativeSupportTicketPortal(config(),transport);
  await expect(portal.prepare(headers(),'acme','{"ticketId":"ticket-1"}','key-1')).resolves.toMatchObject({status:'draft'});
  await expect(portal.decide(headers(),'acme','binding-1','{"action":"approve"}','key-2')).resolves.toMatchObject({status:'approved'});
  await expect(portal.respond(headers(),'acme','binding-1','{"message":"Published"}','key-3')).resolves.toMatchObject({status:'published'});
  const [prepare,decide,respond]=transport.mock.calls;
  expect(prepare[0].toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/support/ticket-portal');
  expect(decide[0].toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/support/ticket-portal/binding-1/decisions');
  expect(respond[0].toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/support/ticket-portal/binding-1/responses');
  for(const [call,key,body] of [[prepare,'key-1','{"ticketId":"ticket-1"}'],[decide,'key-2','{"action":"approve"}'],[respond,'key-3','{"message":"Published"}']] as const){
   expect(call[1]).toBe('POST');
   expect(call[2].get('content-type')).toBe('application/json');
   expect(call[2].get('idempotency-key')).toBe(key);
   expect(call[3]).toBe(body);
  }
 });

 it('rejects an unknown Holding or host before any request',async()=>{
  const transport=vi.fn();
  const portal=createNativeSupportTicketPortal(config(),transport);
  await expect(portal.workspace(headers(),'other')).rejects.toMatchObject({status:503,code:'NATIVE_SUPPORT_TICKET_PORTAL_AUTHORITY_INVALID'});
  const foreign=headers();foreign.set('host','evil.example.com');
  await expect(portal.workspace(foreign,'acme')).rejects.toMatchObject({status:503,code:'NATIVE_SUPPORT_TICKET_PORTAL_AUTHORITY_INVALID'});
  expect(transport).not.toHaveBeenCalled();
 });

 it('preserves the owner status and code the portal-availability predicate relies on',async()=>{
  for(const [status,code] of [[403,'SUPPORT_PORTAL_FORBIDDEN'],[404,'SUPPORT_PORTAL_NOT_INSTALLED']] as const){
   const transport=vi.fn().mockResolvedValue(new Response(JSON.stringify({error:{code,message:'Denied'}}),{status,headers:{'content-type':'application/json'}}));
   const portal=createNativeSupportTicketPortal(config(),transport);
   await expect(portal.workspace(headers(),'acme','?ticketId=ticket-1')).rejects.toMatchObject({status,code});
  }
 });

 it('fails closed on a malformed success envelope',async()=>{
  const transport=vi.fn().mockResolvedValue(new Response(JSON.stringify({data:null}),{status:200}));
  const portal=createNativeSupportTicketPortal(config(),transport);
  await expect(portal.workspace(headers(),'acme')).rejects.toMatchObject({status:503,code:'NATIVE_SUPPORT_TICKET_PORTAL_RESPONSE_INVALID'});
 });

 it('admits loopback 3101 only with the explicit production opt-in and rejects reserved ports',()=>{
  expect(()=>createNativeSupportTicketPortal(config({privateBaseUrl:'http://127.0.0.1:3101'}),vi.fn())).toThrow();
  expect(()=>createNativeSupportTicketPortal(config({privateBaseUrl:'http://127.0.0.1:3101',production:true}),vi.fn())).not.toThrow();
  for(const port of [3000,3001,3100,3103,5432,8080,3200]){
   expect(()=>createNativeSupportTicketPortal(config({privateBaseUrl:`http://127.0.0.1:${port}`,production:true}),vi.fn())).toThrow();
  }
 });
});
