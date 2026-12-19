import {beforeEach,afterEach,expect,it,vi} from 'vitest';
import type {ComponentProps} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
vi.mock('server-only',()=>({}));
const owner=vi.hoisted(()=>({request:vi.fn()}));
vi.mock("@erpx/platform-runtime-server/public/native-http",()=>({nativeRequest:owner.request}));
vi.mock('next/headers',()=>({headers:async()=>new Headers({host:'tenant.example.test',origin:'https://tenant.example.test',cookie:'session=value'})}));
vi.mock('next/navigation',()=>({useRouter:()=>({push:vi.fn(),replace:vi.fn(),refresh:vi.fn(),prefetch:vi.fn()}),usePathname:()=>'/legal-portal/tenant',useSearchParams:()=>new URLSearchParams(),redirect:(href:string)=>{throw Error(`REDIRECT:${href}`);}}));
import {existsSync,readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import Page from '@erpx/product-legal-portal-ui/routes/legal-portal/[holdingSlug]/page';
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

const root=resolve(__dirname,'../../..');
const read=(path:string)=>readFileSync(resolve(root,path),'utf8');
const HTTP='modules/legal/server/src/adapters/native_r3_legal_portal/http.rs';
const DOMAIN='modules/legal/server/src/adapters/native_r3_legal_portal/domain.rs';
const CONTINUATION='modules/legal/server/src/adapters/legal_enrollment_continuation_http.rs';
it('retires the TS portal bridge and catch-all route with no app re-exports',()=>{
 for(const file of ['products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/native-portal.ts','products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/[[...path]]/route.ts','apps/legal-portal/src/app/api/legal-portal/[holdingSlug]/[[...path]]/route.ts'])expect(existsSync(resolve(root,file)),file).toBe(false);
});
it('native portal detail serves the exact route, disables signing and maps the unavailable share',()=>{
 const http=read(HTTP);
 expect(http).toContain('"/api/legal-portal/{holding_slug}/{share_id}", get(detail)');
 expect(http).toContain('"/api/legal-portal/{holding_slug}/presentation-snapshot"');
 expect(read(DOMAIN)).toContain('signingEnabled:false');
 expect(http).toContain('"LEGAL_SHARE_UNAVAILABLE"');expect(http).toContain('"This share expired or is unavailable."');
});
it('native portal download returns raw bytes with the native attachment headers',()=>{
 const http=read(HTTP);
 expect(http).toContain('"/api/legal-portal/{holding_slug}/{share_id}/download"');
 expect(http).toContain(`"attachment; filename=\\"document\\"; filename*=UTF-8''{}"`);
 expect(http).toContain('"private, no-store"');expect(http).toContain('"x-content-type-options"');
});
it('native portal unknown sub-paths keep the origin, command-key and refusal contract',()=>{
 const http=read(HTTP);
 expect(http).toContain('"/api/legal-portal/{holding_slug}/{share_id}/{*rest}"');
 expect(http).toContain('async fn unknown_portal');expect(http).toContain('"Unknown portal resource."');expect(http).toContain('"Unknown portal action."');
 expect(http).toContain('"ORIGIN_FORBIDDEN"');expect(http).toContain('"COMMAND_KEY_REQUIRED"');
});
it('native portal enroll keeps the origin guard, 16 KB bound and refusal codes',()=>{
 const http=read(HTTP);
 expect(http).toContain('"/api/legal-portal/enroll", post(enroll)');
 expect(http).toContain('"Request exceeds 16 KB."');expect(http).toContain('ENROLL_BODY_LIMIT + 1');
 expect(read(DOMAIN)).toContain('pub const ENROLL_BODY_LIMIT: usize = 16000;');
 expect(http).toContain('{"data":{"enrolled":true}}');
 expect(http).toContain('"INVITATION_RATE_LIMIT"');expect(http).toContain('"Try again later or use the verification email already sent."');
 expect(http).toContain('"LEGAL_ENROLLMENT_ACCOUNT_REQUIRED"');expect(http).toContain('"Continue invitation enrollment on ERPX Account."');
});
it('native portal continue rechecks the share, refuses a missing share and 303s to the exact target',()=>{
 const http=read(HTTP);
 expect(http).toContain('"/api/legal-portal/{holding_slug}/continue"');
 expect(http).toContain('"INVALID_INVITATION_RETURN"');expect(http).toContain('"Invalid invitation return."');
 expect(http).toContain('{"data":{"target":target}}');
 const continuation=read(CONTINUATION);
 expect(continuation).toContain('StatusCode::SEE_OTHER');expect(continuation).toContain('"no-referrer"');expect(continuation).toContain('"private, no-store"');
});
it('composition mounts the snapshot, continue and enroll native routers',()=>{
 const composition=read('platform/composition/src/private_development_api.rs');
 expect(composition).toContain('native_r3_legal_portal::router_with_snapshot(');
 expect(composition).toContain('native_r3_legal_portal::continue_router(');
 expect(composition).toContain('native_r3_legal_portal::enroll_router(');
});
