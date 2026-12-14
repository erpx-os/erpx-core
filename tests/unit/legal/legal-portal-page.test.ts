import {beforeEach,afterEach,expect,it,vi} from 'vitest';
import type {ComponentProps} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
vi.mock('server-only',()=>({}));
const owner=vi.hoisted(()=>({request:vi.fn()}));
vi.mock("@erpx/platform-runtime-server/public/native-http",()=>({nativeRequest:owner.request}));
vi.mock('next/headers',()=>({headers:async()=>new Headers({host:'tenant.example.test',origin:'https://tenant.example.test',cookie:'session=value'})}));
vi.mock('next/navigation',()=>({useRouter:()=>({push:vi.fn(),replace:vi.fn(),refresh:vi.fn(),prefetch:vi.fn()}),usePathname:()=>'/legal-portal/tenant',useSearchParams:()=>new URLSearchParams(),redirect:(href:string)=>{throw Error(`REDIRECT:${href}`);}}));
import Page from '@erpx/product-legal-portal-ui/routes/legal-portal/[holdingSlug]/page';
import {nativeLegalPortalDetail,nativeLegalPortalDownload,nativeLegalPortalUnknown} from '../../../products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/native-portal';
import {LegalPortal} from '@erpx/legal-ui/components/legal-portal';
const privateMarker='PRIVATE_LEGAL_PORTAL_UNUSED_SOURCE';
const nativePortalConfig=JSON.stringify({privateBaseUrl:'http://127.0.0.1:3199',timeoutMs:2000,holdings:[{origin:'https://tenant.example.test',holdingSlug:'tenant',holdingId:'holding-one'}]});
const share={id:'share-1',document_id:privateMarker,name:'Reviewed shared agreement',checksum:privateMarker,expires_at:1890000000000,user_id:privateMarker,version:7};
const detail={shareId:'share-1',kind:'contract',doc:{id:privateMarker,name:'Reviewed shared agreement',body:'Approved shared contract body',version:7,checksum:'native-document-checksum',object_key:privateMarker},comments:[{body:'Approved external comment',created_at:25,created_by:privateMarker}],envelopes:[],billing:[],signingEnabled:false};
let wireShares:typeof share[],wirePreferences:{pinnedIds:string[]|null;version:number},wireScope:string;
beforeEach(()=>{vi.resetAllMocks();vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG',nativePortalConfig);wireShares=[share];wirePreferences={pinnedIds:['share:share-1'],version:8};wireScope='a'.repeat(64);owner.request.mockImplementation(async(url:URL)=>{const selected=url.searchParams.get('share');return new Response(JSON.stringify({data:{initial:wireShares,...(selected?{initialDetail:detail}:{}),preferences:wirePreferences,commandScope:wireScope}}),{status:200,headers:{'content-type':'application/json'}});});vi.stubGlobal('fetch',vi.fn(()=>{throw Error('UNEXPECTED_LEGAL_PAGE_GET');}));});
afterEach(()=>{vi.unstubAllGlobals();vi.unstubAllEnvs();});
const page=(selected?:string,slug='tenant')=>Page({params:Promise.resolve({holdingSlug:slug}),searchParams:Promise.resolve(selected?{share:selected}:{})});
const props=async(selected?:string)=>(await page(selected)).props as ComponentProps<typeof LegalPortal>;
it('projects only consumed original share and preference display values at the actual Server Page Client boundary',async()=>{
 const value=await props('share-1');expect(value.initial).toEqual([{id:'share-1',name:'Reviewed shared agreement',version:7,expires_at:1890000000000}]);expect(value.quickAccessPreferences).toEqual({pinnedIds:['share:share-1'],version:8});expect(value.initialDetail).toMatchObject({shareId:'share-1',doc:{version:7,checksum:'native-document-checksum'},comments:[{body:'Approved external comment',created_at:25}]});expect(JSON.stringify(value)).not.toContain(privateMarker);expect(value.quickAccessItems[0].href).toContain('share=share-1');expect(owner.request).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({search:'?share=share-1'}),expect.objectContaining({method:'GET',headers:expect.objectContaining({host:'tenant.example.test',origin:'https://tenant.example.test',cookie:'session=value'})}),2000);
});
it('forwards the session headers to the native snapshot route without a share when none is selected',async()=>{
 await page();const [url,init]=owner.request.mock.calls[0] as [URL,{method:string;headers:Record<string,string>}];
 expect(String(url)).toBe('http://127.0.0.1:3199/api/legal-portal/tenant/presentation-snapshot');expect(init.method).toBe('GET');
 expect(init.headers).toMatchObject({host:'tenant.example.test',origin:'https://tenant.example.test',cookie:'session=value'});
});
it('renders actual selected original content and initial share list without a mount discovery request',async()=>{
 const selected=renderToStaticMarkup(await page('share-1'));expect(selected).toContain('Approved shared contract body');expect(selected).toContain('Approved external comment');expect(selected).not.toContain(privateMarker);const list=renderToStaticMarkup(await page());expect(list).toContain('Reviewed shared agreement');expect(list).toContain('v7');expect(list).not.toContain(privateMarker);expect(globalThis.fetch).not.toHaveBeenCalled();
});
it('retains the same command scope key on source refresh and isolates a different native scope',async()=>{
 const first=await page();wireShares=[{...share,version:8}];wirePreferences={pinnedIds:null,version:9};expect((await page()).key).toEqual(first.key);wireScope='b'.repeat(64);const second=await page();expect(second.key).not.toEqual(first.key);expect(String(second.key)).not.toContain(privateMarker);
});
it('preserves native purchase omission rules: present only when the native snapshot carries it',async()=>{
 expect((await props('share-1')).initialDetail).not.toHaveProperty('purchase');
 const purchase={settleExisting:true,history:false,revision:'rev-1'};
 owner.request.mockResolvedValue(new Response(JSON.stringify({data:{initial:wireShares,initialDetail:{...detail,purchase},preferences:wirePreferences,commandScope:wireScope}}),{status:200}));
 expect((await props('share-1')).initialDetail?.purchase).toEqual(purchase);
});
it('maps a native 401 snapshot denial to the login redirect with the exact share return path',async()=>{
 owner.request.mockResolvedValue(new Response(JSON.stringify({error:{code:'UNAUTHENTICATED',message:'Sign in required.'}}),{status:401}));
 await expect(page('share-1')).rejects.toThrow('REDIRECT:/login?next='+encodeURIComponent('/legal-portal/tenant?share=share-1'));
});
it('native snapshot bridge fails closed on drifted replies',async()=>{
 const good={initial:wireShares,initialDetail:detail,preferences:wirePreferences,commandScope:wireScope},reply=(data:unknown)=>new Response(JSON.stringify({data}),{status:200});
 owner.request.mockResolvedValue(reply({...good,extra:true}));
 await expect(page('share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 owner.request.mockResolvedValue(reply({initial:wireShares,preferences:wirePreferences,commandScope:wireScope}));
 await expect(page('share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 owner.request.mockResolvedValue(reply({...good,initialDetail:{...detail,signingEnabled:true}}));
 await expect(page('share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 owner.request.mockResolvedValue(reply({...good,initialDetail:{...detail,purchase:null}}));
 await expect(page('share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 owner.request.mockResolvedValue(reply({...good,initialDetail:{...detail,shareId:'other-share'}}));
 await expect(page('share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 owner.request.mockResolvedValue(reply({initial:wireShares,initialDetail:detail,preferences:wirePreferences,commandScope:wireScope}));
 await expect(page()).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 owner.request.mockResolvedValue(reply({...good,commandScope:'not-a-scope'}));
 await expect(page('share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
});
it('native snapshot bridge fails closed on unknown Holding, bad config and transport failure',async()=>{
 await expect(page('share-1','unknown')).rejects.toMatchObject({status:404,code:'NOT_FOUND'});
 vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG','');
 await expect(page('share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_CONFIGURATION_INVALID'});
 vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG',nativePortalConfig);
 owner.request.mockRejectedValue(new Error('transport down'));
 await expect(page('share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_UNAVAILABLE'});
});
const nativeDetailRequest=()=>({headers:new Headers({host:'tenant.example.test',origin:'https://tenant.example.test',cookie:'session=value'})}) as Request;
const nativeDetailWire={shareId:'share-1',kind:'contract',doc:{id:'doc-1',name:'Agreement',body:'Body',version:7,checksum:'digest'},comments:[{body:'Comment',created_at:25}],envelopes:[],billing:[]};
it('native portal detail forwards the session headers, validates the wire and disables signing',async()=>{
 owner.request.mockResolvedValue(new Response(JSON.stringify({data:nativeDetailWire}),{status:200,headers:{'content-type':'application/json'}}));
 await expect(nativeLegalPortalDetail(nativeDetailRequest(),'tenant','share-1')).resolves.toEqual({...nativeDetailWire,signingEnabled:false});
 const [url,init]=owner.request.mock.calls[0] as [URL,{method:string;headers:Record<string,string>}];
 expect(String(url)).toBe('http://127.0.0.1:3199/api/legal-portal/tenant/share-1');expect(init.method).toBe('GET');
 expect(init.headers).toMatchObject({host:'tenant.example.test',origin:'https://tenant.example.test',cookie:'session=value'});
});
it('native portal detail maps native errors and fails closed on drift, unknown Holding and missing config',async()=>{
 owner.request.mockResolvedValue(new Response(JSON.stringify({error:{code:'LEGAL_SHARE_UNAVAILABLE',message:'This share expired or is unavailable.'}}),{status:404}));
 await expect(nativeLegalPortalDetail(nativeDetailRequest(),'tenant','share-1')).rejects.toMatchObject({status:404,code:'LEGAL_SHARE_UNAVAILABLE',message:'This share expired or is unavailable.'});
 owner.request.mockResolvedValue(new Response(JSON.stringify({data:{...nativeDetailWire,shareId:'other-share'}}),{status:200}));
 await expect(nativeLegalPortalDetail(nativeDetailRequest(),'tenant','share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 owner.request.mockResolvedValue(new Response(JSON.stringify({data:{...nativeDetailWire,extra:true}}),{status:200}));
 await expect(nativeLegalPortalDetail(nativeDetailRequest(),'tenant','share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 await expect(nativeLegalPortalDetail(nativeDetailRequest(),'unknown','share-1')).rejects.toMatchObject({status:404,code:'NOT_FOUND'});
 vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG','');
 await expect(nativeLegalPortalDetail(nativeDetailRequest(),'tenant','share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_CONFIGURATION_INVALID'});
});
it('native portal download forwards the session headers and returns raw bytes with the native attachment headers',async()=>{
 owner.request.mockResolvedValue(new Response(new Uint8Array([37,80,68,70,45,49]),{status:200,headers:{'content-type':'application/pdf','content-disposition':"attachment; filename*=UTF-8''fictional-original.pdf",'cache-control':'private, no-store','x-content-type-options':'nosniff'}}));
 const response=await nativeLegalPortalDownload(nativeDetailRequest(),'tenant','share-1');
 expect(response.status).toBe(200);expect(response.headers.get('content-type')).toBe('application/pdf');
 expect(response.headers.get('content-disposition')).toContain('attachment;');expect(response.headers.get('cache-control')).toBe('private, no-store');expect(response.headers.get('x-content-type-options')).toBe('nosniff');
 expect([...new Uint8Array(await response.arrayBuffer())]).toEqual([37,80,68,70,45,49]);
 const [url,init]=owner.request.mock.calls[0] as [URL,{method:string;headers:Record<string,string>}];
 expect(String(url)).toBe('http://127.0.0.1:3199/api/legal-portal/tenant/share-1/download');expect(init.method).toBe('GET');
 expect(init.headers).toMatchObject({host:'tenant.example.test',origin:'https://tenant.example.test',cookie:'session=value'});
});
it('native portal download maps native denials and fails closed on drift, unknown Holding, bad config and transport failure',async()=>{
 owner.request.mockResolvedValue(new Response(JSON.stringify({error:{code:'LEGAL_SHARE_UNAVAILABLE',message:'This share expired or is unavailable.'}}),{status:404}));
 await expect(nativeLegalPortalDownload(nativeDetailRequest(),'tenant','share-1')).rejects.toMatchObject({status:404,code:'LEGAL_SHARE_UNAVAILABLE',message:'This share expired or is unavailable.'});
 owner.request.mockResolvedValue(new Response(new Uint8Array([1]),{status:200,headers:{'content-type':'application/pdf'}}));
 await expect(nativeLegalPortalDownload(nativeDetailRequest(),'tenant','share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 await expect(nativeLegalPortalDownload(nativeDetailRequest(),'unknown','share-1')).rejects.toMatchObject({status:404,code:'NOT_FOUND'});
 owner.request.mockRejectedValue(new Error('transport down'));
 await expect(nativeLegalPortalDownload(nativeDetailRequest(),'tenant','share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_UNAVAILABLE'});
 vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG','');
 await expect(nativeLegalPortalDownload(nativeDetailRequest(),'tenant','share-1')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_CONFIGURATION_INVALID'});
});
it('native portal unknown GET forwards method, suffix and session headers and maps the native refusal',async()=>{
 owner.request.mockResolvedValue(new Response(JSON.stringify({error:{code:'NOT_FOUND',message:'Unknown portal resource.'}}),{status:404}));
 await expect(nativeLegalPortalUnknown(nativeDetailRequest(),'tenant','/share-1/extra','GET')).rejects.toMatchObject({status:404,code:'NOT_FOUND',message:'Unknown portal resource.'});
 const [url,init]=owner.request.mock.calls[0] as [URL,{method:string;headers:Record<string,string>}];
 expect(String(url)).toBe('http://127.0.0.1:3199/api/legal-portal/tenant/share-1/extra');expect(init.method).toBe('GET');
 expect(init.headers).toMatchObject({host:'tenant.example.test',origin:'https://tenant.example.test',cookie:'session=value'});
 expect(init.headers).not.toHaveProperty('idempotency-key');
});
it('native portal unknown POST forwards the command key and maps native context denials',async()=>{
 owner.request.mockResolvedValue(new Response(JSON.stringify({error:{code:'UNAUTHENTICATED',message:'Sign in required.'}}),{status:401}));
 await expect(nativeLegalPortalUnknown(nativeDetailRequest(),'tenant','/share-1/nope','POST','command-key-1')).rejects.toMatchObject({status:401,code:'UNAUTHENTICATED',message:'Sign in required.'});
 const [url,init]=owner.request.mock.calls[0] as [URL,{method:string;headers:Record<string,string>}];
 expect(String(url)).toBe('http://127.0.0.1:3199/api/legal-portal/tenant/share-1/nope');expect(init.method).toBe('POST');
 expect(init.headers).toMatchObject({host:'tenant.example.test',origin:'https://tenant.example.test',cookie:'session=value','idempotency-key':'command-key-1'});
 owner.request.mockResolvedValue(new Response(JSON.stringify({error:{code:'NOT_FOUND',message:'Unknown portal action.'}}),{status:404}));
 await expect(nativeLegalPortalUnknown(nativeDetailRequest(),'tenant','/share-1/nope','POST','command-key-1')).rejects.toMatchObject({status:404,code:'NOT_FOUND',message:'Unknown portal action.'});
});
it('native portal unknown fails closed on a success reply, unknown Holding, transport failure and bad config',async()=>{
 owner.request.mockResolvedValue(new Response(JSON.stringify({data:[]}),{status:200}));
 await expect(nativeLegalPortalUnknown(nativeDetailRequest(),'tenant','/share-1/extra','GET')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID'});
 await expect(nativeLegalPortalUnknown(nativeDetailRequest(),'unknown','/share-1/extra','GET')).rejects.toMatchObject({status:404,code:'NOT_FOUND'});
 expect(owner.request).toHaveBeenCalledTimes(1);
 owner.request.mockRejectedValue(new Error('transport down'));
 await expect(nativeLegalPortalUnknown(nativeDetailRequest(),'tenant','/share-1/extra','GET')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_UNAVAILABLE'});
 vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG','');
 await expect(nativeLegalPortalUnknown(nativeDetailRequest(),'tenant','/share-1/extra','GET')).rejects.toMatchObject({status:503,code:'NATIVE_LEGAL_PORTAL_CONFIGURATION_INVALID'});
});
