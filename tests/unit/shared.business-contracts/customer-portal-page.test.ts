import {beforeEach,afterEach,expect,it,vi} from 'vitest';
import {isValidElement,type ReactNode,type ReactElement,type ComponentProps} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
vi.mock('server-only',()=>({}));
const owner=vi.hoisted(()=>({binding:vi.fn(),session:vi.fn(),native:vi.fn()}));
vi.mock("@erpx/identity-access-server/public/authorization",()=>({currentSession:owner.session}));
vi.mock('next/headers',()=>({headers:async()=>new Headers({host:'tenant.example.invalid',cookie:'session=fixture',origin:'https://tenant.example.invalid'})}));
vi.mock("@erpx/platform-runtime-server/public/native-http",()=>({nativeRequest:owner.native}));
vi.mock("@erpx/platform-runtime-server/public/runtime",()=>({holdingBindingBySlug:owner.binding}));
vi.mock("@erpx/work-projection-server/public/page-error",()=>({pageError:(error:unknown)=>{throw error;}}));
vi.mock('next/navigation',()=>({useRouter:()=>({push:vi.fn(),replace:vi.fn(),refresh:vi.fn(),prefetch:vi.fn()}),usePathname:()=>'/customer-portal/tenant',useSearchParams:()=>new URLSearchParams(),redirect:(href:string)=>{throw Error(`REDIRECT:${href}`);}}));

import CustomerPortalPage from '@erpx/product-portal-ui/routes/customer-portal/[holdingSlug]/page';
import {CustomerPortalActions} from '@erpx/customer-authority-ui/components/customer-portal-actions';
import {QuickAccessShelf} from '@erpx/work-projection-ui/components/quick-access/shelf';

const privateMarker='PRIVATE_PORTAL_SOURCE_SENTINEL';
const purchase={settleExisting:true,history:true,revision:'opaque-purchase',identityRevision:'opaque-identity',nativeGrant:{secret:privateMarker}};
const record={binding_id:'binding',binding_version:2,order_id:'order',number:'SO-ORIGINAL',kind:'sales',state:'fulfilled',due_date:'2026-10-20',currency:'THB',updated_at:25,fulfillments:[{number:'DELIVERY-1',createdAt:12,privateSource:privateMarker}],actions:[{action:'acknowledge_delivery',createdAt:15,privateSource:privateMarker}],sharedFiles:[{linkId:'shared-link',label:'Reviewed delivery preview',previewAvailable:true,objectKey:privateMarker}],purchase,email:privateMarker,sessionToken:privateMarker};
const nativeConfig=(holdingSlug:string)=>JSON.stringify({privateBaseUrl:'http://127.0.0.1:44997',host:'tenant.example.invalid',holdingSlug,timeoutMs:1000});
const holdingsConfig=()=>JSON.stringify({privateBaseUrl:'http://127.0.0.1:44997',timeoutMs:1000,holdings:[{origin:'https://tenant.example.invalid',holdingSlug:'tenant',holdingId:'holding-one'},{origin:'https://another.example.invalid',holdingSlug:'another-tenant',holdingId:'holding-two'}]});
let account:{userId:string;email:string;authority:{secret:string}};
let items:unknown[];
let preference:unknown;
beforeEach(()=>{vi.resetAllMocks();account={userId:'verified-customer-one',email:'first@fixture.invalid',authority:{secret:privateMarker}};items=[record];preference={pinnedIds:['order:binding'],version:9};owner.binding.mockResolvedValue({id:'holding-one'});owner.session.mockImplementation(async()=>({session:{user:{id:account.userId,email:account.email,emailVerified:true}}}));vi.stubEnv('ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG',nativeConfig('tenant'));owner.native.mockImplementation(async(url:URL)=>String(url).endsWith('/quick-access')?Response.json({data:preference}):Response.json({data:{items}}));vi.stubGlobal('fetch',vi.fn(()=>{throw Error('UNEXPECTED_PORTAL_SSR_GET');}));});
afterEach(()=>{vi.unstubAllGlobals();vi.unstubAllEnvs();});
function find<Props>(node:ReactNode,type:ReactElement['type']):ReactElement<Props>|undefined{if(Array.isArray(node)){for(const child of node){const result=find<Props>(child,type);if(result)return result;}return;}if(!isValidElement<{children?:ReactNode}>(node))return;if(node.type===type)return node as ReactElement<Props>;return find<Props>(node.props.children,type);}
const page=(holdingSlug='tenant')=>CustomerPortalPage({params:Promise.resolve({holdingSlug})});

it('passes only consumed public order actions preview labels flags and exact response fields from the actual async Portal page',async()=>{
 const tree=await page(),actions=find<ComponentProps<typeof CustomerPortalActions>>(tree,CustomerPortalActions),shelf=find<ComponentProps<typeof QuickAccessShelf>>(tree,QuickAccessShelf);
 expect(actions).toBeDefined();expect(shelf).toBeDefined();expect(actions!.props).toEqual({holdingSlug:'tenant',bindingId:'binding',bindingVersion:2,purchase:{settleExisting:true,history:true,revision:'opaque-purchase',identityRevision:'opaque-identity'},actions:[{action:'acknowledge_delivery'}],sharedFiles:[{linkId:'shared-link',label:'Reviewed delivery preview',previewAvailable:true}]});
 expect(shelf!.props.initialPreferences).toEqual({pinnedIds:['order:binding'],version:9});expect(JSON.stringify([actions!.props,shelf!.props])).not.toContain(privateMarker);expect(owner.session).toHaveBeenCalledTimes(1);expect(owner.native).toHaveBeenCalledTimes(2);const [url,init,timeoutMs]=owner.native.mock.calls[0]!;expect(String(url)).toBe('http://127.0.0.1:44997/api/customer-portal/tenant');expect(init).toMatchObject({method:'GET',headers:{host:'tenant.example.invalid',accept:'application/json',cookie:'session=fixture',origin:'https://tenant.example.invalid'}});expect(timeoutMs).toBe(1000);const [prefUrl,prefInit]=owner.native.mock.calls[1]!;expect(String(prefUrl)).toBe('http://127.0.0.1:44997/api/customer-portal/tenant/quick-access');expect(prefInit).toMatchObject({method:'GET',headers:{host:'tenant.example.invalid',cookie:'session=fixture',origin:'https://tenant.example.invalid'}});
});

it('resets account-owned Client state when another verified account has a lower authoritative shortcut version at the same tenant',async()=>{
 const first=await page(),firstShelf=find(first,QuickAccessShelf),firstActions=find(first,CustomerPortalActions);
 account={userId:'verified-customer-two',email:'second@fixture.invalid',authority:{secret:privateMarker}};preference={pinnedIds:null,version:0};items=[{...record,binding_id:'second-binding',order_id:'second-order',purchase:{...purchase,identityRevision:'second-opaque-identity'}}];
 const second=await page(),secondShelf=find<ComponentProps<typeof QuickAccessShelf>>(second,QuickAccessShelf),secondActions=find(second,CustomerPortalActions);
 expect(secondShelf!.props.initialPreferences).toEqual({pinnedIds:null,version:0});for(const [left,right] of [[firstShelf,secondShelf],[firstActions,secondActions]]){expect(left!.key).not.toBeNull();expect(right!.key).not.toEqual(left!.key);expect(String(right!.key)).not.toContain(account.userId);expect(String(right!.key)).not.toContain(account.email);}
});

it('keeps stable account Holding keys across ordinary source and shortcut revisions but changes them for another Holding',async()=>{
 const first=await page();preference={pinnedIds:null,version:10};items=[{...record,binding_version:3,purchase:{...purchase,revision:'updated-purchase'}}];const revised=await page();for(const type of [QuickAccessShelf,CustomerPortalActions])expect(find(revised,type)!.key).toEqual(find(first,type)!.key);owner.binding.mockResolvedValue({id:'holding-two'});vi.stubEnv('ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG',nativeConfig('another-tenant'));expect(find(await page('another-tenant'),QuickAccessShelf)!.key).not.toEqual(find(first,QuickAccessShelf)!.key);
});

it('renders the actual initial document delivery shortcuts and reviewed files without a client GET',async()=>{
 const tree=await page(),html=renderToStaticMarkup(tree);for(const label of ['Customer documents','SO-ORIGINAL','DELIVERY-1','Reviewed delivery preview'])expect(html).toContain(label);expect(html).not.toContain(privateMarker);expect(globalThis.fetch).not.toHaveBeenCalled();expect(owner.native).toHaveBeenCalledTimes(2);
});

it('preserves legacy controls and retained read-only source revisions without serializing an authority snapshot',async()=>{
 items=[{...record,purchase:undefined}];expect(find<ComponentProps<typeof CustomerPortalActions>>(await page(),CustomerPortalActions)!.props.purchase).toBeUndefined();
 items=[{...record,purchase:{...purchase,settleExisting:false}}];const tree=await page(),actions=find<ComponentProps<typeof CustomerPortalActions>>(tree,CustomerPortalActions);expect(actions!.props.purchase).toEqual({settleExisting:false,history:true,revision:'opaque-purchase',identityRevision:'opaque-identity'});expect(JSON.stringify(actions!.props)).not.toContain(privateMarker);
});

it('resolves a non-first holding from a two-entry holdings configuration by slug',async()=>{
 vi.stubEnv('ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG',holdingsConfig());
 const tree=await page('another-tenant');
 expect(owner.native).toHaveBeenCalledTimes(2);const [url,init,timeoutMs]=owner.native.mock.calls[0]!;expect(String(url)).toBe('http://127.0.0.1:44997/api/customer-portal/another-tenant');expect(init).toMatchObject({method:'GET',headers:{host:'another.example.invalid',accept:'application/json',cookie:'session=fixture',origin:'https://tenant.example.invalid'}});expect(timeoutMs).toBe(1000);expect(String(owner.native.mock.calls[1]![0])).toBe('http://127.0.0.1:44997/api/customer-portal/another-tenant/quick-access');expect(find<ComponentProps<typeof CustomerPortalActions>>(tree,CustomerPortalActions)!.props.holdingSlug).toBe('another-tenant');
});

it('fails closed with 503 for a slug absent from a two-entry holdings configuration',async()=>{
 vi.stubEnv('ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG',holdingsConfig());
 await expect(page('missing-tenant')).rejects.toMatchObject({status:503,code:'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID'});
 expect(owner.native).not.toHaveBeenCalled();
});
