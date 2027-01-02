import { afterEach, beforeEach, expect, it, vi } from "vitest";
const { workFetch } = vi.hoisted(() => ({ workFetch: vi.fn() }));
vi.mock("@erpx/work-projection-ui/lib/work-fetch", () => ({ workFetch }));
import { createLegalCommandClient } from "@erpx/platform-shared-ui/lib/legal/command-client";

const path = "/api/v1/holdings/acme/legal";
const input = { action: "create", title: "Contract question", metadata: { subject: "Thai text ไทย" } };
let storage: Map<string, string>;
beforeEach(() => {
  storage = new Map();
  vi.stubGlobal("sessionStorage", {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
    removeItem: (key: string) => storage.delete(key),
  });
  workFetch.mockReset();
});
afterEach(() => vi.unstubAllGlobals());

it("recovers a committed command whose response was lost using the exact saved body and key after refresh", async () => {
  workFetch.mockRejectedValueOnce(new TypeError("connection lost after commit"));
  const first = createLegalCommandClient("company-a:command");
  await expect(first(path, input)).rejects.toThrow("connection lost");
  const original = workFetch.mock.calls[0][1];
  const refreshed = createLegalCommandClient("company-a:command");
  expect(refreshed.hasPending()).toBe(true);
  workFetch.mockResolvedValueOnce(Response.json({ data: { id: "committed-item", replayed: true } }));
  await expect(refreshed.recover()).resolves.toEqual({ input, data: { id: "committed-item", replayed: true } });
  expect(workFetch.mock.calls[1]).toEqual([path, original]);
  expect(refreshed.hasPending()).toBe(false);
  expect(storage.size).toBe(0);
});

it("blocks changed details or another action while the result is uncertain", async () => {
  workFetch.mockRejectedValueOnce(new TypeError("disconnected"));
  const send = createLegalCommandClient("company-a:command");
  await expect(send(path, input)).rejects.toThrow("disconnected");
  await expect(send(path, { ...input, title: "Changed" })).rejects.toThrow("uncertain result");
  await expect(send(`${path}/release-acceptance`, input)).rejects.toThrow("uncertain result");
  expect(workFetch).toHaveBeenCalledTimes(1);
});

it.each([408, 429, 500, 503])("retains the original command for recovery after HTTP %s", async status => {
  workFetch.mockResolvedValueOnce(Response.json({ error: { message: "Try later" } }, { status }));
  const send = createLegalCommandClient("company-a:command");
  await expect(send(path, input)).rejects.toThrow("Try later");
  expect(send.hasPending()).toBe(true);
  expect(storage.size).toBe(1);
});

it.each([401, 403, 409, 422])("clears a definitively rejected HTTP %s even if a proxy returns HTML", async status => {
  workFetch.mockResolvedValueOnce(new Response("<html>Rejected</html>", { status }));
  const send = createLegalCommandClient("company-a:command");
  await expect(send(path, input)).rejects.toThrow("request was rejected");
  expect(send.hasPending()).toBe(false);
  workFetch.mockResolvedValueOnce(Response.json({ data: { id: "new-item" } }));
  await expect(send(path, { ...input, title: "Reviewed details" })).resolves.toEqual({ id: "new-item" });
});

it("retains an unreadable successful response because the command may have committed", async () => {
  workFetch.mockResolvedValueOnce(new Response("truncated", { status: 200 }));
  const send = createLegalCommandClient("company-a:command");
  await expect(send(path, input)).rejects.toThrow("recover this action");
  expect(send.hasPending()).toBe(true);
});

it("prevents a second in-flight request from reaching the server", async () => {
  let finish!: (response: Response) => void;
  workFetch.mockReturnValueOnce(new Promise<Response>(resolve => { finish = resolve; }));
  const send = createLegalCommandClient("company-a:command");
  const pending = send(path, input);
  await expect(send(path, input)).rejects.toThrow("Wait for the current");
  expect(workFetch).toHaveBeenCalledTimes(1);
  finish(Response.json({ data: { id: "one-item" } }));
  await expect(pending).resolves.toEqual({ id: "one-item" });
});

it("keeps recovery isolated to the saved work context", async () => {
  workFetch.mockRejectedValueOnce(new TypeError("disconnected"));
  await expect(createLegalCommandClient("company-a:command")(path, input)).rejects.toThrow();
  const other = createLegalCommandClient("company-b:command");
  expect(other.hasPending()).toBe(false);
  await expect(other.recover()).resolves.toBeNull();
  expect(workFetch).toHaveBeenCalledTimes(1);
});

import {existsSync,readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {legalPortalSnapshot} from '@erpx/legal-ui/lib/portal-snapshot';
const root=resolve(__dirname,'../../..');
const legalRead=(path:string)=>readFileSync(resolve(root,path),'utf8');
const sharedSource={shareId:'actual-share',kind:'contract',doc:{name:'Actual authorized shared version',body:'Current expressly shared document content.',version:3,checksum:'pinned-sha',object_key:'private-storage-secret'},comments:[{body:'External discussion only',created_at:1}],billing:[{id:'entry',title:'Own submitted hours',state:'submitted',data:{minutes:30,amount:0,evidence:'Private source field unused by these controls'}}],envelopes:[{id:'envelope',state:'sent',consent:'Original recorded consent',signer_state:'pending',expires_at:1}],signingEnabled:false,purchase:{settleExisting:true,history:true,revision:'minimal-revision'},sessionId:'private-session-secret',grants:['private-grant']};
it('retires the TypeScript LegalPortal component with the Dioxus legal-portal crate present',()=>{expect(existsSync(resolve(root,'modules/legal/ui/src/components/legal-portal.tsx'))).toBe(false);expect(existsSync(resolve(root,'products/legal-portal/ui-dioxus/src/lib.rs'))).toBe(true);expect(legalRead('products/legal-portal/ui-dioxus/src/lib.rs')).toContain('LegalPortalEntry');expect(legalRead('products/legal-portal/ui-dioxus/src/lib.rs')).toContain('PortalHome');});
it('retires the TypeScript LegalPortal draft boundary with the Dioxus legal UI present',()=>{expect(existsSync(resolve(root,'modules/legal/ui/src/components/legal-portal-draft-boundary.tsx'))).toBe(false);expect(existsSync(resolve(root,'products/legal/ui/src/lib.rs'))).toBe(true);expect(legalRead('products/legal/ui/src/lib.rs')).toContain('LegalHome');});
it('serializes only the exact Portal presentation fields without private session, grant or unused file metadata',()=>{const snapshot=legalPortalSnapshot(sharedSource);expect(JSON.stringify(snapshot)).not.toMatch(/private-storage-secret|private-session-secret|private-grant|Private source field unused/);expect(Object.keys(snapshot.doc).sort()).toEqual(['body','checksum','name','version']);expect(snapshot.billing[0].data).toEqual({minutes:'30',amount:'0'});expect(snapshot.purchase).toEqual({settleExisting:true,history:true,revision:'minimal-revision'});});

import {legalActionPurchased} from '@erpx/legal-server/public/rules/purchases';
it('separates active Legal amendment from retained comment, hold and original document workflow controls',()=>{
 const draining={newWork:false,settleExisting:true,history:true,revision:'actual-current'},purchases={'legal.contracts':draining,'legal.documents':draining,'legal.access':draining,'legal.obligations':draining};
 for(const action of ['create','update','document','share','revision.create','finance.prepare'])expect(legalActionPurchased(purchases,'contract',action)).toBe(false);
 for(const action of ['comment','transition','hold.acknowledge','hold.release','approval.decide','share.revoke'])expect(legalActionPurchased(purchases,'contract',action)).toBe(true);
 expect(legalActionPurchased({...purchases,'legal.documents':{...draining,settleExisting:false}},'contract','approval.decide')).toBe(false);
 expect(legalActionPurchased({...purchases,'legal.access':{...draining,settleExisting:false}},'contract','share.revoke')).toBe(false);
 expect(legalActionPurchased(purchases,'matter','comment')).toBe(false);
 expect(legalActionPurchased(undefined,'contract','create')).toBe(true);
});

import {legalWorkspaceSnapshot} from '@erpx/legal-ui/lib/workspace-snapshot';
it('keeps owner download content and checksums while omitting private Legal File pointers from browser snapshots',()=>{
 const source={item:{id:'actual-contract'},documents:[{id:'actual-original',item_id:'actual-contract',version:2,name:'Approved original.pdf',media_type:'application/pdf',checksum:'current-checksum',bytes:100,body:'',created_by:'authorized-owner',created_at:1,locked:true,object_key:'private/canonical/original',attachment_link_id:'private-link-id',attachment_source_id:'private-source-id'}],events:[],members:[],holds:[],links:[],comments:[],envelopes:[],shares:[],submissions:[]} as unknown as Parameters<typeof legalWorkspaceSnapshot>[0],snapshot=legalWorkspaceSnapshot(source);
 expect(snapshot.documents).toEqual([expect.objectContaining({id:'actual-original',checksum:'current-checksum',version:2,object_key:null})]);expect(JSON.stringify(snapshot)).not.toMatch(/private\/canonical|private-link-id|private-source-id|attachment_link_id|attachment_source_id/);expect(source.documents[0].object_key).toBe('private/canonical/original');
});

it('retains exact Legal hold and existing retention duties after inactive without admitting new policy or business work',()=>{
 const inactive={newWork:false,settleExisting:false,history:true,revision:'actual-inactive-history'},purchases={'legal.contracts':inactive,'legal.obligations':inactive,'legal.documents':inactive,'legal.access':inactive};
 for(const action of ['hold.create','hold.acknowledge','hold.request-release','hold.release','retention.assign','retention.request','retention.approve','retention.retry','retention.cancel','retention.approve-policy','retention.retire-policy'])expect(legalActionPurchased(purchases,'contract',action)).toBe(true);
 for(const action of ['retention.policy','create','update','document','comment','share','approval.open'])expect(legalActionPurchased(purchases,'contract',action)).toBe(false);
});

import {createLegalPortalCommandClient} from '@erpx/legal-ui/lib/portal-command-client';
import {legalPortalUploadFingerprintInput} from '@erpx/platform-contracts/legal-portal-upload';
const portalBase='/api/legal-portal/h001',portalSource={shareId:'actual-share',version:3,checksum:'immutable-shared-revision'},portalInput={action:'comment',shareId:'actual-share',body:'Original submitted discussion'};
function portalTransport(){const transport=vi.fn();vi.stubGlobal('fetch',transport);return transport;}
it('recovers a lost public Portal response after refresh with the exact saved body and key under its original account session',async()=>{
 const transport=portalTransport();transport.mockRejectedValueOnce(new TypeError('lost after actual commit'));const send=createLegalPortalCommandClient(portalBase,'account-session-a');await expect(send.command(portalSource,portalInput)).rejects.toThrow('lost');const original=transport.mock.calls[0];expect(send.pending()).toMatchObject({kind:'command',shareId:'actual-share'});expect(createLegalPortalCommandClient(portalBase,'account-session-b').pending()).toBeNull();
 const refreshed=createLegalPortalCommandClient(portalBase,'account-session-a');transport.mockResolvedValueOnce(Response.json({data:{id:'actual-share'}}));expect(await refreshed.recover()).toMatchObject({attempt:{source:portalSource,body:JSON.stringify(portalInput)},data:{id:'actual-share'}});expect(transport.mock.calls[1]).toEqual(original);expect(refreshed.pending()).toBeNull();expect(storage.size).toBe(0);
});
it.each([null,{}, {id:'another-share'}, {id:123}])('keeps uncertain Portal work when a successful response has no exact owner acknowledgement (%j)',async data=>{
 const transport=portalTransport();transport.mockResolvedValueOnce(Response.json({data}));const send=createLegalPortalCommandClient(portalBase,'account-session-a');await expect(send.command(portalSource,portalInput)).rejects.toThrow('exact shared-document action');expect(send.pending()).toBeTruthy();await expect(send.command(portalSource,{...portalInput,body:'Later unsent draft'})).rejects.toThrow('uncertain result');expect(transport).toHaveBeenCalledTimes(1);
});
it('retains the public command through an unreadable acknowledgement and later auth denial without treating a lost committed receipt as a new request',async()=>{
 const transport=portalTransport(),send=createLegalPortalCommandClient(portalBase,'account-session-a');transport.mockResolvedValueOnce(new Response('truncated',{status:200}));await expect(send.command(portalSource,portalInput)).rejects.toThrow('could not be read');const original=transport.mock.calls[0];transport.mockResolvedValueOnce(Response.json({error:{message:'Current session revoked'}},{status:403}));await expect(send.recover()).rejects.toThrow('Current session revoked');expect(send.pending()).toBeTruthy();transport.mockResolvedValueOnce(Response.json({data:{id:'actual-share'}}));await send.recover();expect(transport.mock.calls[1]).toEqual(original);expect(transport.mock.calls[2]).toEqual(original);expect(send.pending()).toBeNull();
});
it('allows a corrected Portal draft after an initial definitive validation rejection while retaining unknown server failures for exact retry',async()=>{
 const transport=portalTransport(),send=createLegalPortalCommandClient(portalBase,'account-session-a');transport.mockResolvedValueOnce(Response.json({error:{message:'Invalid comment'}},{status:422}));await expect(send.command(portalSource,portalInput)).rejects.toThrow('Invalid comment');expect(send.pending()).toBeNull();const corrected={...portalInput,body:'Corrected submitted discussion'};transport.mockResolvedValueOnce(Response.json({error:{message:'Gateway disconnected'}},{status:503}));await expect(send.command(portalSource,corrected)).rejects.toThrow('Gateway disconnected');expect(send.pending()).toBeTruthy();expect(transport.mock.calls[1][1].headers['Idempotency-Key']).not.toBe(transport.mock.calls[0][1].headers['Idempotency-Key']);
});
it('blocks a changed share revision or duplicate in-flight public command while retaining the original submitted body',async()=>{
 let finish!:(response:Response)=>void;const transport=portalTransport(),send=createLegalPortalCommandClient(portalBase,'account-session-a');transport.mockReturnValueOnce(new Promise<Response>(resolve=>{finish=resolve;}));const pending=send.command(portalSource,portalInput);await expect(send.command(portalSource,portalInput)).rejects.toThrow('Wait for the current');finish(Response.json({data:{id:'wrong-share'}}));await expect(pending).rejects.toThrow('exact shared-document action');await expect(send.command({...portalSource,version:4},portalInput)).rejects.toThrow('uncertain result');expect(transport).toHaveBeenCalledTimes(1);expect(JSON.parse(transport.mock.calls[0][1].body).body).toBe('Original submitted discussion');
});
it('recovers a public upload only with the same original bytes, name and media type after refresh, without persisting document bytes',async()=>{
 const transport=portalTransport(),send=createLegalPortalCommandClient(portalBase,'account-session-a'),file=new File(['%PDF-original private selected bytes'],'Retained original.pdf',{type:'application/pdf'});transport.mockRejectedValueOnce(new TypeError('lost upload response'));await expect(send.upload(portalSource,file)).rejects.toThrow('lost upload');const original=transport.mock.calls[0];expect([...storage.values()].join('')).not.toContain('private selected bytes');const refreshed=createLegalPortalCommandClient(portalBase,'account-session-a');expect(refreshed.pending()).toMatchObject({kind:'upload',needsFile:true,name:file.name});await expect(refreshed.recover()).rejects.toThrow('Reselect the same');const changed=new File([(await file.text()).replace('original','changed!')],file.name,{type:file.type});expect(changed.size).toBe(file.size);await expect(refreshed.recover(changed)).rejects.toThrow('uncertain result');expect(transport).toHaveBeenCalledTimes(1);
 transport.mockImplementationOnce(async(_path,options)=>Response.json({data:{id:options.headers['Idempotency-Key']}}));expect(await refreshed.recover(file)).toMatchObject({data:{id:original[1].headers['Idempotency-Key']}});expect(transport.mock.calls[1]).toEqual(original);expect(refreshed.pending()).toBeNull();
});
it('keeps an upload with an invalid receipt and refuses a different command until the original file key is acknowledged',async()=>{
 const transport=portalTransport(),send=createLegalPortalCommandClient(portalBase,'account-session-a'),file=new File(['%PDF-current original'],'Revision.pdf',{type:'application/pdf'});transport.mockResolvedValueOnce(Response.json({data:{id:'actual-share'}}));await expect(send.upload(portalSource,file)).rejects.toThrow('exact shared-document action');await expect(send.command(portalSource,portalInput)).rejects.toThrow('uncertain result');transport.mockImplementationOnce(async(_path,options)=>Response.json({data:{id:options.headers['Idempotency-Key']}}));const result=await send.recover();expect(result?.file).toBe(file);expect(transport.mock.calls[1][1]).toEqual(transport.mock.calls[0][1]);expect(send.pending()).toBeNull();
});
it('refuses persisted cross-origin or other-share upload paths before public retry can send private draft data',async()=>{
 const transport=portalTransport();storage.set('erpx:legal-portal:account-session-a',JSON.stringify({kind:'command',path:'https://untrusted.invalid/collect',key:crypto.randomUUID(),source:portalSource,body:JSON.stringify(portalInput),uncertain:true}));const send=createLegalPortalCommandClient(portalBase,'account-session-a');expect(send.pending()).toBeNull();expect(await send.recover()).toBeNull();expect(transport).not.toHaveBeenCalled();
});

async function uploadOutcome(options:RequestInit){
 if(!(options.body instanceof File))throw Error('The exact retained upload File is required');
 const file=options.body,key=new Headers(options.headers).get('Idempotency-Key');if(!key)throw Error('The original upload key is required');
 const hex=(bytes:ArrayBuffer)=>Array.from(new Uint8Array(bytes),byte=>byte.toString(16).padStart(2,'0')).join(''),checksum=hex(await crypto.subtle.digest('SHA-256',await file.arrayBuffer())),requestFingerprint=hex(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(legalPortalUploadFingerprintInput({shareId:portalSource.shareId,name:file.name,mediaType:file.type,bytes:file.size,checksum}))));
 return {id:key,requestFingerprint,outcome:'not-applied'};
}
it('releases only a parsed exact owner not-applied outcome while retaining the selected file for an explicit new request',async()=>{
 const transport=portalTransport(),send=createLegalPortalCommandClient(portalBase,'account-session-a'),file=new File(['%PDF-retained original'],'Review.pdf',{type:'application/pdf'});transport.mockRejectedValueOnce(new TypeError('lost response'));await expect(send.upload(portalSource,file)).rejects.toThrow('lost response');const first=transport.mock.calls[0];transport.mockImplementationOnce(async(_path:string,options:RequestInit)=>Response.json({data:{uploadOutcome:await uploadOutcome(options)}}));await expect(send.recover()).rejects.toThrow('not applied');expect(send.pending()).toBeNull();expect(storage.size).toBe(0);expect(await file.text()).toBe('%PDF-retained original');expect(transport.mock.calls[1]).toEqual(first);
 transport.mockImplementationOnce(async(_path:string,options:RequestInit)=>Response.json({data:{id:new Headers(options.headers).get('Idempotency-Key')}}));expect((await send.upload(portalSource,file)).file).toBe(file);expect(transport.mock.calls[2][1].headers['Idempotency-Key']).not.toBe(first[1].headers['Idempotency-Key']);
});
it.each(['key','fingerprint','outcome','missing','extra'] as const)('retains unknown upload work for a mismatched or malformed not-applied proof (%s)',async mismatch=>{
 const transport=portalTransport(),send=createLegalPortalCommandClient(portalBase,'account-session-a'),file=new File(['%PDF-original'],'Retained.pdf',{type:'application/pdf'});transport.mockRejectedValueOnce(new TypeError('lost response'));await expect(send.upload(portalSource,file)).rejects.toThrow('lost response');transport.mockImplementationOnce(async(_path:string,options:RequestInit)=>{const proof:Record<string,unknown>={...await uploadOutcome(options)};if(mismatch==='key')proof.id='another-request';if(mismatch==='fingerprint')proof.requestFingerprint='another-body';if(mismatch==='outcome')proof.outcome='applied';if(mismatch==='missing')delete proof.requestFingerprint;if(mismatch==='extra')proof.privateSource={object_key:'must-never-be-a-proof'};return Response.json({data:{uploadOutcome:proof}});});await expect(send.recover()).rejects.toThrow('could not be confirmed');expect(send.pending()).toMatchObject({kind:'upload',shareId:portalSource.shareId});await expect(send.command(portalSource,portalInput)).rejects.toThrow('uncertain result');expect(transport).toHaveBeenCalledTimes(2);
});
it('keeps an ordinary unknown409 even if its error body resembles an upload outcome',async()=>{
 const transport=portalTransport(),send=createLegalPortalCommandClient(portalBase,'account-session-a'),file=new File(['%PDF-original'],'Retained.pdf',{type:'application/pdf'});transport.mockRejectedValueOnce(new TypeError('lost response'));await expect(send.upload(portalSource,file)).rejects.toThrow('lost response');transport.mockImplementationOnce(async(_path:string,options:RequestInit)=>Response.json({data:{uploadOutcome:await uploadOutcome(options)}},{status:409}));await expect(send.recover()).rejects.toThrow('not acknowledged');expect(send.pending()).toBeTruthy();
});
it('does not accept an upload outcome as confirmation of an unknown comment',async()=>{
 const transport=portalTransport(),send=createLegalPortalCommandClient(portalBase,'account-session-a');transport.mockRejectedValueOnce(new TypeError('lost response'));await expect(send.command(portalSource,portalInput)).rejects.toThrow('lost response');transport.mockResolvedValueOnce(Response.json({data:{uploadOutcome:{id:'unrelated',requestFingerprint:'unrelated',outcome:'not-applied'}}}));await expect(send.recover()).rejects.toThrow('could not be confirmed');expect(send.pending()).toMatchObject({kind:'command',shareId:portalSource.shareId});
});

import {createLegalDocumentUploadClient,legalDocumentUploadAcknowledged} from '@erpx/legal-ui/lib/document-upload-client';
import {legalCommandAcknowledged} from '@erpx/platform-shared-ui/lib/legal/command-acknowledgement';
it.each([{id:'another-record',version:8},{id:'original-record',version:7},{id:'original-record'},{},null])('retains an internal Legal mutation until its exact record/version is acknowledged (%j)',async data=>{
 workFetch.mockResolvedValueOnce(Response.json({data}));const send=createLegalCommandClient('actual-work-context',{strictOwnerReceipt:true}),body={action:'update',id:'original-record',expectedVersion:7,item:{title:'Submitted original'}};await expect(send(path,body)).rejects.toThrow('did not acknowledge');expect(send.hasPending()).toBe(true);expect(workFetch.mock.calls[0][3]).toBe('caller');workFetch.mockResolvedValueOnce(Response.json({data:{id:'original-record',version:8}}));expect(await send.recover()).toMatchObject({input:body,data:{id:'original-record',version:8}});expect(workFetch.mock.calls[1][1]).toEqual(workFetch.mock.calls[0][1]);
});
it('keeps native Legal preview errors, batch item receipts and queued inspection contracts distinct from record mutation receipts',()=>{
 expect(legalCommandAcknowledged(path,{action:'import.preview',rows:[{},{}]},{rows:[{}],errors:[{row:2,message:'Original invalid row'}],count:2,digest:'actual-preview-digest'},true)).toBe(true);expect(legalCommandAcknowledged(path,{action:'import.commit',rows:[{},{}]},{items:[{id:'only-one',version:1}]},true)).toBe(false);expect(legalCommandAcknowledged(path,{action:'import.commit',rows:[{},{}]},{items:[{id:'one',version:1},{id:'two',version:1}]},true)).toBe(true);expect(legalCommandAcknowledged(path+'/documents/original/verify',{}, {id:'record',jobId:'queued-original',state:'queued'},true)).toBe(true);expect(legalCommandAcknowledged(path+'/documents/original/verify',{}, {id:'record',state:'queued'},true)).toBe(false);expect(legalCommandAcknowledged(path,{action:'create'},{id:'record',version:7},true)).toBe(false);
});
it('publishes no saved-form event before parsed owner acknowledgement and retains the original submitted edit revision through uncertain recovery',async()=>{
 let revision='submitted',finish!:(response:Response)=>void;const form={getAttribute:()=>revision},dispatchEvent=vi.fn();vi.stubGlobal('window',{dispatchEvent});vi.stubGlobal('document',{activeElement:{closest:()=>form}});const send=createLegalCommandClient('actual-work-context',{strictOwnerReceipt:true}),body={action:'update',id:'original-record',expectedVersion:7};workFetch.mockReturnValueOnce(new Promise<Response>(resolve=>{finish=resolve;}));const pending=send(path,body);revision='later-unsent-edit';finish(Response.json({data:{id:'wrong-record',version:8}}));await expect(pending).rejects.toThrow('did not acknowledge');expect(dispatchEvent).not.toHaveBeenCalled();workFetch.mockResolvedValueOnce(Response.json({data:{id:'original-record',version:8}}));await send.recover();const saved=dispatchEvent.mock.calls.map(([event])=>event as CustomEvent).find(event=>event.type==='erpx:record-command-saved');expect(saved?.detail).toEqual({form,formEditVersion:'submitted'});expect(revision).toBe('later-unsent-edit');
});
it('recovers an internal upload after refresh using its original record version/key and exact same bytes without persisting file content',async()=>{
 const file=new File(['%PDF-original private file'],'Original.pdf',{type:'application/pdf'}),send=createLegalDocumentUploadClient(path,'actual-work-context');workFetch.mockRejectedValueOnce(new TypeError('lost after file commit'));await expect(send.upload({id:'original-record',version:7},file)).rejects.toThrow('lost');const original=workFetch.mock.calls[0];expect(original[3]).toBe('caller');expect([...storage.values()].join('')).not.toContain('private file');const refreshed=createLegalDocumentUploadClient(path,'actual-work-context');expect(refreshed.pending()).toMatchObject({id:'original-record',version:7,needsFile:true});await expect(refreshed.recover()).rejects.toThrow('Reselect the same');const changed=new File(['%PDF-changed! private file'],file.name,{type:file.type});expect(changed.size).toBe(file.size);await expect(refreshed.recover(changed)).rejects.toThrow('original file');expect(workFetch).toHaveBeenCalledTimes(1);workFetch.mockResolvedValueOnce(Response.json({data:{id:'original-record',version:8,documentId:'immutable-document'}}));expect(await refreshed.recover(file)).toEqual({id:'original-record',version:8,documentId:'immutable-document'});expect(workFetch.mock.calls[1]).toEqual(original);expect(refreshed.pending()).toBeNull();expect(createLegalDocumentUploadClient(path,'other-work-context').pending()).toBeNull();
});
it.each([{id:'other',version:8,documentId:'doc'},{id:'original-record',version:7,documentId:'doc'},{id:'original-record',version:8}])('keeps the original internal file and key when an upload receipt is incomplete or foreign (%j)',async data=>{
 const file=new File(['%PDF-current original'],'Original.pdf',{type:'application/pdf'}),send=createLegalDocumentUploadClient(path,'actual-work-context');workFetch.mockResolvedValueOnce(Response.json({data}));await expect(send.upload({id:'original-record',version:7},file)).rejects.toThrow('exact Legal document upload');expect(send.pending()).toBeTruthy();await expect(send.upload({id:'original-record',version:8},file)).rejects.toThrow('original file');workFetch.mockResolvedValueOnce(Response.json({data:{id:'original-record',version:8,documentId:'immutable-document'}}));await send.recover();expect(workFetch.mock.calls[1][1]).toEqual(workFetch.mock.calls[0][1]);
});
it('acknowledges an executed import only with the original item, next version and both immutable document/copy identities',()=>{
 const source={id:'original-contract',version:7},receipt={id:source.id,version:8,documentId:'signed-original',executedCopyId:'independently-reviewable-copy'};expect(legalDocumentUploadAcknowledged(receipt,source,true)).toBe(true);for(const data of [{...receipt,id:'other-contract'},{...receipt,version:9},{...receipt,executedCopyId:undefined},{...receipt,documentId:''},null])expect(legalDocumentUploadAcknowledged(data,source,true)).toBe(false);
});

it('retires the TypeScript LegalPortal counsel billing drawer with the Dioxus legal-portal billing present',()=>{expect(existsSync(resolve(root,'modules/legal/ui/src/components/legal-portal.tsx'))).toBe(false);expect(existsSync(resolve(root,'products/legal-portal/ui-dioxus/src/screens.rs'))).toBe(true);expect(legalRead('products/legal-portal/ui-dioxus/src/lib.rs')).toContain('billing_ready');});
it('retires the TypeScript LegalPortal counsel billing acknowledgement with the Dioxus legal UI present',()=>{expect(existsSync(resolve(root,'modules/legal/ui/src/components/legal-portal.tsx'))).toBe(false);expect(existsSync(resolve(root,'products/legal/ui/src/screens.rs'))).toBe(true);expect(legalRead('products/legal/ui/src/screens.rs')).toContain('LegalHome');});
it('retires the TypeScript LegalPortal billing trigger guard with the Dioxus legal-portal present',()=>{expect(existsSync(resolve(root,'modules/legal/ui/src/components/legal-portal.tsx'))).toBe(false);expect(existsSync(resolve(root,'products/legal-portal/ui-dioxus/src/lib.rs'))).toBe(true);expect(legalRead('products/legal-portal/ui-dioxus/src/lib.rs')).toContain('PortalHome');});

it.each(['mine','deadlines'] as const)('retires the TypeScript Legal %s queue components with the Dioxus legal UI present',()=>{
 expect(existsSync(resolve(root,'modules/legal/ui/src/components/legal-workspace.tsx'))).toBe(false);
 expect(existsSync(resolve(root,'modules/legal/ui/src/components/legal-work-queue.tsx'))).toBe(false);
 expect(existsSync(resolve(root,'products/legal/ui/src/screens.rs'))).toBe(true);
 expect(legalRead('products/legal/ui/src/lib.rs')).toContain('MineList');
 expect(legalRead('products/legal/ui/src/lib.rs')).toContain('DeadlineList');
});
it('retires the TypeScript LegalWorkspace parent handoff with the Dioxus LegalHome present',()=>{expect(existsSync(resolve(root,'modules/legal/ui/src/components/legal-workspace.tsx'))).toBe(false);expect(existsSync(resolve(root,'products/legal/ui/src/lib.rs'))).toBe(true);expect(legalRead('products/legal/ui/src/screens.rs')).toContain('LegalHome');});
it('retires the TypeScript LegalWorkQueue denial reader with the Dioxus legal UI present',()=>{expect(existsSync(resolve(root,'modules/legal/ui/src/components/legal-work-queue.tsx'))).toBe(false);expect(existsSync(resolve(root,'products/legal/ui/src/lib.rs'))).toBe(true);expect(legalRead('products/legal/ui/src/lib.rs')).toContain('DeadlineList');});
