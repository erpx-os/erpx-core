import {afterEach,expect,it,vi} from 'vitest';
import {build} from 'esbuild';
import {chromium,expect as browserExpect} from '@playwright/test';
import {existsSync,readdirSync,readFileSync} from 'node:fs';
import {createServer} from 'node:http';
import {recordTarget,recordDrawerHref,recordCanonicalHref,withoutRecordDrawer,followupCreationHref} from '@erpx/records-ui/lib/record-drawer';
import {canonicalUiHref,destinations,destinationTrail} from '@erpx/work-projection-ui/lib/destination-registry';
import {canonicalDestinationLinks} from '@erpx/work-projection-ui/lib/destination-links';
import {destinationProduct} from '@erpx/platform-contracts/product-registry';
import {productPageAllowed} from '@erpx/platform-runtime-ui/lib/product-route-policy';
import {productEntryCapability} from '@erpx/commercial-server/public/rules/product-entry-capability';
import {productNavigationHref} from '@erpx/work-projection-ui/lib/product-navigation';
import {customerFollowupChangeInput,customerFollowupCreateInput,NativeFollowupError} from '../../../modules/sales/ui/src/public/native-sales-followups';
const recordDrawerHarness=vi.hoisted(()=>({active:false,states:[] as unknown[],stateCursor:0,refs:[] as {current:unknown}[],refCursor:0,effects:[] as (()=>void|(()=>void))[],contentNode:undefined as unknown}));
vi.mock('react',async importOriginal=>{
 const actual=await importOriginal<typeof import('react')>();
 return {...actual,
  useState:(initial:unknown)=>{
   if(!recordDrawerHarness.active)return actual.useState(initial);
   const index=recordDrawerHarness.stateCursor++;
   if(!(index in recordDrawerHarness.states))recordDrawerHarness.states[index]=index===0&&recordDrawerHarness.contentNode?recordDrawerHarness.contentNode:initial;
   return [recordDrawerHarness.states[index],(next:unknown)=>{recordDrawerHarness.states[index]=typeof next==='function'?(next as (previous:unknown)=>unknown)(recordDrawerHarness.states[index]):next;}];
  },
  useRef:(initial:unknown)=>{
   if(!recordDrawerHarness.active)return actual.useRef(initial);
   const index=recordDrawerHarness.refCursor++;
   return recordDrawerHarness.refs[index]??(recordDrawerHarness.refs[index]={current:initial});
  },
  useEffect:(effect:()=>void|(()=>void),dependencies:readonly unknown[])=>{
   if(!recordDrawerHarness.active)return actual.useEffect(effect,dependencies);
   recordDrawerHarness.effects.push(effect);
  }
 };
});
vi.mock('react-dom',()=>({createPortal:(children:unknown)=>children}));
vi.mock("@erpx/platform-ui/components/workspace",()=>({WorkspaceDetail:(props:{children?:unknown})=>props.children}));
vi.mock("@erpx/platform-ui/components/workspace-overlay",()=>({useWorkspaceOverlay:()=>({editors:0})}));
vi.mock("@erpx/records-ui/components/record-workspace",()=>({useRecordWorkspace:()=>({host:null})}));
vi.mock("@erpx/platform-shared-ui/lib/destination-search",()=>({useSearchParams:()=>({get:()=>null})}));
vi.mock("@erpx/platform-shared-ui/lib/destination-router",()=>({useRouter:()=>({push:vi.fn(),replace:vi.fn(),refresh:vi.fn(),back:vi.fn()})}));
vi.mock("@erpx/platform-ui/components/dialog",()=>({Dialog:(props:{children?:unknown})=>props.children}));
vi.mock("@erpx/platform-ui/components/button",()=>({Button:(props:{children?:unknown})=>props.children}));
vi.mock("@erpx/platform-ui/components/record-context",()=>({EmbeddedRecord:(props:{children?:unknown})=>props.children}));
vi.mock("@erpx/work-projection-ui/lib/context-switch",()=>({registerUnsavedWork:()=>()=>{}}));
vi.mock('server-only',()=>({}));
import {RecordDrawer} from '@erpx/records-ui/components/record-drawer';
const base='/holdings/acme';
it('opens a quotation in the selected Company and preserves the exact public list return',()=>{
  vi.stubEnv('ERPX_COMPANY_ADDRESS_ROUTING','acme');
  try {
    const current='/acme-co/bangkok/sales/documents/quote?tag=a&tag=b';
    const selectedBase=`${base}/branches/bangkok`;
    const target={kind:'order' as const,id:'quote-1',args:{view:'quote'}};
    const owner=recordDrawerHref(current,target,'acme',selectedBase,'acme-co');
    const scope={audience:'sales' as const,holdingSlug:'acme',companySlug:'acme-co'};
    const opened=new URL(productNavigationHref(owner,scope).href);
    expect(opened.pathname).toBe('/acme-co/bangkok/sales/documents/quote/quote-1/overview');
    expect(opened.searchParams.get('returnTo')).toBe(current);
    expect(recordDrawerHref(current,target,'acme',`${base}/branches/other`,'acme-co')).toBe(current);
    expect(recordDrawerHref(current,target,'acme',selectedBase,'other-company')).toBe(current);
  } finally {
    vi.unstubAllEnvs();
  }
});

it('opens an order-scoped follow-up creation drawer from a genuine quotation',()=>{
 vi.stubEnv('ERPX_COMPANY_ADDRESS_ROUTING','acme');
 try {
  const href=followupCreationHref(base,'quote-1');
  expect(href).toBe(`${base}/customers-sales/sales/followups?new=1&orderId=quote-1`);
  expect(canonicalUiHref(href)).toBe(href);
  // Creation is a collection action, never a record ID that could be forged.
  expect(recordTarget(href,base)).toBeNull();
  const scope={audience:'sales' as const,holdingSlug:'acme',companySlug:'acme-co'};
  const navigation=productNavigationHref(href,scope),opened=new URL(navigation.href);
  expect(opened.pathname).toBe('/acme-co/sales/followups');
  expect(opened.searchParams.get('new')).toBe('1');
  expect(opened.searchParams.get('orderId')).toBe('quote-1');
  // Same-app navigation keeps the Sales client runtime, so the form drawer hydrates.
  expect(navigation.handoff).toBe(false);
  const branchBase=`${base}/branches/bangkok`,branchHref=followupCreationHref(branchBase,'quote-1');
  expect(branchHref).toBe(`${branchBase}/customers-sales/sales/followups?new=1&orderId=quote-1`);
  expect(recordTarget(branchHref,branchBase)).toBeNull();
  const branchNavigation=productNavigationHref(branchHref,scope),branchOpened=new URL(branchNavigation.href);
  expect(branchOpened.pathname).toBe('/acme-co/bangkok/sales/followups');
  expect(branchOpened.searchParams.get('orderId')).toBe('quote-1');
  expect(branchNavigation.handoff).toBe(false);
 } finally {
  vi.unstubAllEnvs();
 }
});

it('wires the quoted-order CTA to a scoped, hydrated follow-up creation drawer',()=>{
 const presenter=readFileSync('platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/commerce/orders/[id]/screen.tsx','utf8');
 // The presenter derives the CTA from the scoped order it already loaded;
 // it must not pay for (or be hidden by) a second TS follow-up workspace read.
 // The destination workspace below remains the authoritative re-check.
 expect(presenter).not.toContain('customerFollowupWorkspace(actor, id)');
 expect(presenter).not.toContain('@erpx/sales-server/public/customer-followups');
 expect(presenter).toContain('const canAssignFollowup = !printing && (order.kind === "quote" || order.kind === "sales") && hasPermission(actor, "commerce.sales");');
 expect(presenter).toContain('{canAssignFollowup && (');
 expect(presenter).toContain('followupCreationHref(base, id)');
 const oasis=presenter.slice(presenter.indexOf('async function OasisSalesDocument'),presenter.indexOf('export default async function OrderPage'));
 expect(oasis).toContain('followupCreationHref(base, order.id)');
 expect(oasis).toContain('Assign customer follow-up');
 expect(presenter).not.toMatch(/canAssignFollowup[^\n]*purchase\?\.newWork/);
 const view=readFileSync('modules/sales/ui/src/components/customers/sales-views.tsx','utf8');
 expect(view).toContain('linkedSource ? { ...query, kind: "all" } : query');
 expect(view).toContain('const orderId = queryValue(query, "orderId")');
 expect(view).toContain('nativeCustomerFollowupWorkspaceRead(actor, orderId, incoming).catch(() => null)');
 expect(view).not.toContain('@erpx/sales-server/public/customer-followups');
 expect(view).toContain('const sourceUnavailable = newForm && !!orderId && !source;');
 expect(view).toContain('newForm = query.new === "1" && (data.canCreateFollowup || linkedSource)');
 expect(view).toContain('showCreate && <HubCreate');
 expect(view).toMatch(/<CustomerFollowupForm base=\{base\} order=\{source\.order\}[^\n]*inlineCreate \/>/);
});

it('accepts a versioned source order on create only with new-record expectedVersion 1',()=>{
 const create={orderId:'quote-1',expectedVersion:1,ownerId:'owner-1',dueDate:'2026-09-22',nextAction:'Call the customer about installation requirements'};
 expect(customerFollowupCreateInput(create)).toEqual(create);
 // A signed/confirmed quotation is version >= 2; sending that source version
 // as the create expectedVersion is rejected by the TS ingress here and by
 // the Rust domain contract below, byte-for-byte, before any write.
 for(const sourceVersion of [2,3,7]){
  let error:unknown;
  try{customerFollowupCreateInput({...create,expectedVersion:sourceVersion});}catch(caught){error=caught;}
  expect(error,`source version ${sourceVersion}`).toBeInstanceOf(NativeFollowupError);
  expect((error as NativeFollowupError).code).toBe('CUSTOMER_FOLLOWUP_REQUEST_INVALID');
  expect((error as NativeFollowupError).status).toBe(422);
 }
 // Change actions are the opposite: the existing follow-up row version is real
 // optimistic-concurrency state, so version 2 is accepted there.
 expect(customerFollowupChangeInput({action:'complete',expectedVersion:2,reason:'Recorded outcome'})).toEqual({action:'complete',expectedVersion:2,reason:'Recorded outcome'});
 const rustDomain=readFileSync('modules/sales/server/src/domain/followups.rs','utf8');
 expect(rustDomain).toContain('self.expected_version != 1');
});

it('BLOCKER customer-followups.tsx:46 sends expectedVersion 1 on create, not the source order version',()=>{
 const form=readFileSync('modules/customer-360/ui/src/components/customer-followups.tsx','utf8');
 // Create branch only. The three change branches must keep the existing
 // follow-up row version, and the draft boundary must keep tracking the
 // source order version; only the create command version is the sentinel.
 expect(form).not.toContain('expectedVersion: Number(order.version)');
 expect(form).toMatch(/orderId: order\.id,\s+expectedVersion: 1,/);
 expect(form.match(/expectedVersion: Number\(detail\.row\.version\)/g)).toHaveLength(3);
 expect(form).toContain('props.detail?.row.version??props.order?.version');
});

it('opens distinct Support cases from the product entry and returns to its original filters',()=>{
 const current='/support?company=company&tag=one&tag=two#list';
 const first=recordDrawerHref(current,{kind:'support_ticket',id:'ticket:one%'},'acme',base),second=recordDrawerHref(current,{kind:'support_ticket',id:'ticket-two'},'acme',base);
 expect(new URL(first,'https://erpx.invalid').pathname).toBe(`${base}/customers-sales/customers/service/cases/ticket%3Aone%25/overview`);
 expect(new URL(second,'https://erpx.invalid').pathname).toBe(`${base}/customers-sales/customers/service/cases/ticket-two/overview`);
 expect(withoutRecordDrawer(first,'acme')).toBe(current);expect(withoutRecordDrawer(second,'acme')).toBe(current);
 expect(recordDrawerHref('https://acme.jesadakorn.com/support?company=company',{kind:'support_ticket',id:'ticket-two'},'acme',base)).toContain('ticket-two/overview');
 const nested=recordDrawerHref('/support?company=company&returnTo=%2F%2Fevil.example&detailId=old', {kind:'support_ticket',id:'ticket-two'},'acme',base);expect(withoutRecordDrawer(nested,'acme')).toBe('/support?company=company');
});
it('rejects forged product entry origins and scope bases without changing normal workspace routing',()=>{
 const target={kind:'support_ticket' as const,id:'ticket'};
 for(const current of ['https://evil.example/support','//evil.example/support','/\\evil.example/support','/\\acme.jesadakorn.com/support','/support%2fescape'])expect(recordDrawerHref(current,target,'acme',base)).toBe(current);
 for(const foreign of ['/holdings/northstar','/holdings/acme/branches/main','/holdings/acme/departments/ops'])expect(recordDrawerHref('/support?company=company',target,'acme',foreign)).toBe('/support?company=company');
 for(const scope of [`${base}/branches/main`,`${base}/branches/main/departments/ops`]){const normal=`${scope}/customers-sales/customers/service/cases?q=one`,detail=new URL(recordDrawerHref(normal,target,'acme',scope),'https://erpx.invalid');expect(withoutRecordDrawer(detail.pathname+detail.search,'acme')).toBe(normal);detail.searchParams.set('returnTo','/support?company=company');expect(withoutRecordDrawer(detail.pathname+detail.search,'acme')).not.toBe('/support?company=company');}
 const detail=new URL(recordDrawerHref('/support?company=company',target,'acme',base),'https://erpx.invalid');for(const bad of ['//evil.example/','/\\evil.example/','/finance?company=company']){detail.searchParams.set('returnTo',bad);expect(withoutRecordDrawer(detail.pathname+detail.search,'acme')).not.toBe(bad);}
});
it('keeps repeated collection filters, pagination and focus fragment when closing a path drawer',()=>{
 const current=`${base}/projects-routines/projects?q=desk&filter=a&filter=b&cursor=page2#projects`;
 const selected=recordDrawerHref(current,{kind:'project',id:'project:line / encoded',args:{section:'documents'}});
 expect(new URL(selected,'https://test.invalid').pathname).toBe(`${base}/projects-routines/projects/project%3Aline%20%2F%20encoded/documents`);
 expect(withoutRecordDrawer(selected)).toBe(current);
 expect(new URL(selected,'https://test.invalid').searchParams.has('detailId')).toBe(false);
});
it('preserves exact in-workspace drawer return selectors without allowing scope escapes',()=>{
 const list=`${base}/finance/documents/sales/invoices?tab=invoices&q=issued&tag=one&tag=two#invoices`,detail=new URL(`${base}/finance/documents/invoices/invoice-1/overview`,'https://erpx.invalid');
 detail.searchParams.set('returnTo',list);
 expect(withoutRecordDrawer(detail.pathname+detail.search)).toBe(list);
 detail.searchParams.set('returnTo',`${base}/../other/finance/documents/sales/invoices?tab=invoices`);
 expect(withoutRecordDrawer(detail.pathname+detail.search)).not.toContain('/holdings/other/');
});
it('opens the same record and section from a direct or modified-click link',()=>{
 const target={kind:'stock_position' as const,id:'product:1',args:{warehouseId:'warehouse:2'}};
 expect(recordTarget(recordCanonicalHref(base,target),base)).toEqual({...target,args:{...target.args,section:'overview'}});
 expect(recordTarget(`${base}/services/legal/contract/a%3Ab/documents`,base)).toEqual({kind:'legal',id:'a:b',args:{kind:'contract',section:'documents'}});
 expect(recordTarget(`${base}/people-organization/people/directory/person-id/pay`,base)?.args?.section).toBe('pay');
});
it('keeps print, external origins and other work scopes outside the drawer',()=>{
 expect(recordTarget(`${base}/finance/documents/invoices/1/overview?print=1`,base)).toBeNull();
 expect(recordTarget('https://example.com/holdings/acme/finance/documents/invoices/1/overview',base)).toBeNull();
 expect(recordTarget('/holdings/another/finance/documents/invoices/1/overview',base)).toBeNull();
});
it('does not mistake submenu and creation routes for record IDs',()=>{
 for(const path of ['people/organization','people/payroll','support/incidents','support/sla','people/move','maintenance/plans','requests/new','people-organization/people/directory/current','administration/technology/directory/connections'])expect(recordTarget(`${base}/${path}`,base)).toBeNull();
});
it('normalizes generated owner links and keeps APIs, filters and workspace scope',()=>{
 expect(canonicalUiHref(`${base}/branches/bangkok/departments/sales/technology?view=directory&section=connections&q=Thai&tag=a&tag=b`)).toBe(`${base}/branches/bangkok/departments/sales/administration/technology/directory/connections?q=Thai&tag=a&tag=b`);
 expect(canonicalUiHref(`${base}/finance/setup?step=books&chart=chart-1`)).toBe(`${base}/finance/setup/books?chart=chart-1`);
 expect(canonicalUiHref(`/api/v1${base}/finance/invoices?kind=payable`)).toBe(`/api/v1${base}/finance/invoices?kind=payable`);
 expect(canonicalDestinationLinks({data:{href:'/finance/payments/payment-1',version:7},api:`/api/v1${base}/finance/payments`,input:{path:'finance/payments'}})).toEqual({data:{href:'/finance/cash/payments/payment-1/overview',version:7},api:`/api/v1${base}/finance/payments`,input:{path:'finance/payments'}});
});
it('keeps legacy organization settings navigation on the organization workspace',()=>{
 const legacy=`${base}/people?view=legacy&company=company-1`,expected=`${base}/people-organization/people/organization?view=legacy&company=company-1&tab=settings`;
 expect(canonicalUiHref(legacy)).toBe(expected);
 expect(canonicalUiHref(expected)).toBe(expected);
 expect(canonicalUiHref(canonicalUiHref(legacy))).toBe(expected);
});
it('provides distinct Server Component pages and clickable breadcrumb parents for every destination',()=>{
 const paths=destinations.map(destination=>destination.path);
 expect(new Set(paths).size).toBe(paths.length);
 const page=(path:string)=>{const owner=destinationProduct(path),owned=`apps/${owner==='apps'?'launcher':owner}/src/app/holdings/[holdingSlug]/${path}/page.tsx`;if(existsSync(owned))return owned;for(const entry of readdirSync('apps',{withFileTypes:true}))if(entry.isDirectory()){const candidate=`apps/${entry.name}/src/app/holdings/[holdingSlug]/${path}/page.tsx`;if(existsSync(candidate))return candidate;}return null;};
 for(const path of paths){const file=page(path);expect(file,path).not.toBeNull();expect(readFileSync(file!,'utf8')).not.toMatch(/^['"]use client['"]/);for(const crumb of destinationTrail(base,path).slice(0,-1)){const crumbFile=page(crumb.href!.slice(base.length+1));if(crumbFile)expect(existsSync(crumbFile),crumb.href).toBe(true);}}
 expect(existsSync('src/app/holdings/[holdingSlug]/technology/page.tsx')).toBe(false);
 expect(existsSync('src/app/platform/billing/page.tsx')).toBe(false);
});

it('preserves canonical Purchase and Quotation record identity across repeated normalization and drawer navigation',()=>{
 for(const scope of [base,base+'/branches/bangkok/departments/purchasing'])for(const [view,path] of [['purchase','purchasing/orders'],['quote','customers-sales/sales/documents/quote'],['sales','customers-sales/sales/documents/sales']] as const){
  const legacy=`${scope}/commerce/orders/original-order?view=${view}&tag=one&tag=two&cursor=page2#evidence`,expected=`${scope}/${path}/original-order/overview?tag=one&tag=two&cursor=page2#evidence`;
  expect(canonicalUiHref(legacy)).toBe(expected);
  expect(canonicalUiHref(expected)).toBe(expected);
  expect(canonicalUiHref(canonicalUiHref(expected))).toBe(expected);
  const drawer=recordDrawerHref(`${scope}/${path}?tag=one&tag=two&cursor=page2#records`,{kind:'order',id:'original-order',args:{view}});
  expect(canonicalUiHref(drawer)).toBe(drawer);
  expect(new URL(canonicalUiHref(drawer),'https://test.invalid').pathname).toBe(`${scope}/${path}/original-order/overview`);
  expect(withoutRecordDrawer(drawer)).toBe(`${scope}/${path}?tag=one&tag=two&cursor=page2#records`);
 }
});

it('keeps exact accepted hire handoffs on their owner page instead of treating the path as a Person ID',()=>{
 for(const scope of [base,base+'/branches/bangkok'])for(const section of ['', '/overview']){
  const href=`${scope}/people-organization/people/hire-handoffs/original-handoff${section}?tag=one&tag=two#receipt`;
  expect(canonicalUiHref(href)).toBe(href);expect(canonicalUiHref(canonicalUiHref(href))).toBe(href);
 }
});

it('keeps the accepted hire collection separate from an ordinary Person record across normalization',()=>{
 for(const scope of [base,base+'/branches/bangkok/departments/people']){
  const query='?tag=one&tag=two&cursor=page2#handoffs',expected=`${scope}/people-organization/people/hire-handoffs${query}`;
  expect(canonicalUiHref(`${scope}/people/hire-handoffs${query}`)).toBe(expected);
  expect(canonicalUiHref(expected)).toBe(expected);
  expect(canonicalUiHref(canonicalUiHref(expected))).toBe(expected);
  expect(recordTarget(expected,scope)).toBeNull();
 }
});

it('keeps the exact candidate privacy page and its query separate from ordinary Talent records',()=>{
 for(const suffix of ['', '/overview']){const href=`${base}/people-organization/talent/candidates/original-candidate/privacy${suffix}?tag=one&tag=two#history`;expect(canonicalUiHref(href)).toBe(href);expect(canonicalUiHref(canonicalUiHref(href))).toBe(href);}
});
it('keeps original price-list identity and drawer return filters on Sales instead of requiring the Finance product',()=>{
 for(const scope of [base,base+'/branches/main']){const current=`${scope}/customers-sales/sales/pricing?tag=one&tag=two#prices`,target={kind:'price_list' as const,id:'list:original /version'},href=recordDrawerHref(current,target),url=new URL(href,'https://test.invalid');expect(url.pathname).toBe(`${scope}/customers-sales/sales/pricing/records/price_list/list%3Aoriginal%20%2Fversion/overview`);expect(destinationProduct(url.pathname.slice(scope.length+1))).toBe('sales');expect(canonicalUiHref(href)).toBe(href);expect(canonicalUiHref(canonicalUiHref(href))).toBe(href);expect(recordTarget(href,scope)).toEqual({...target,args:{returnTo:current,section:'overview'}});expect(withoutRecordDrawer(href)).toBe(current);expect(canonicalUiHref(`${scope}/record-details/price_list/original?tag=one&tag=two`)).toBe(`${scope}/customers-sales/sales/pricing/records/price_list/original/overview?tag=one&tag=two`);}
 for(const suffix of ['[id]','[id]/[recordSection]'])for(const slot of ['', '@record/'])expect(existsSync(`apps/sales/src/app/holdings/[holdingSlug]/${slot}customers-sales/sales/pricing/records/price_list/${suffix}/page.tsx`)).toBe(true);
 const path='customers-sales/sales/pricing/records/price_list/original/overview';expect(productPageAllowed('sales',base+'/'+path)).toBe(true);expect(productPageAllowed('finance',base+'/'+path)).toBe(false);expect(productEntryCapability('sales',path)).toBe('sales.orders');
});

class DrawerTarget {
 listeners=new Map<string,(event:unknown)=>void>();
 addEventListener(type:string,listener:(event:unknown)=>void){this.listeners.set(type,listener);}
 removeEventListener(type:string){this.listeners.delete(type);}
 emit(type:string,event:unknown){this.listeners.get(type)?.(event);}
}
class DrawerElement extends DrawerTarget {
 isConnected=true;
 private attributes=new Map<string,string>();
 constructor(private readonly options:{form?:boolean;parentForm?:DrawerElement}={}){super();}
 matches(selector:string){return selector==='form'&&this.options.form===true;}
 closest(selector:string){return selector==='form, [contenteditable="true"]'?this.options.parentForm??null:null;}
 setAttribute(name:string,value:string){this.attributes.set(name,value);}
 getAttribute(name:string){return this.attributes.get(name)??null;}
 querySelector(){return null;}
 removeAttribute(name:string){this.attributes.delete(name);}
 contains(node:unknown){return node===this;}
}
class DrawerMutationObserver {observe(){} disconnect(){}}
afterEach(()=>{recordDrawerHarness.active=false;recordDrawerHarness.states=[];recordDrawerHarness.stateCursor=0;recordDrawerHarness.refs=[];recordDrawerHarness.refCursor=0;recordDrawerHarness.effects=[];recordDrawerHarness.contentNode=undefined;vi.unstubAllGlobals();});
it('keeps a newer RecordDrawer edit dirty when the original command acknowledgement mutates its form stamp',()=>{
 const contentNode=new DrawerElement(),windowTarget=Object.assign(new DrawerTarget(),{location:{href:'https://erpx.example.test/holdings/acme/finance/documents/invoices/1/overview'},history:{state:null}});
 vi.stubGlobal('Element',DrawerElement);vi.stubGlobal('MutationObserver',DrawerMutationObserver);vi.stubGlobal('document',{querySelector:()=>null,querySelectorAll:()=>[]});vi.stubGlobal('window',windowTarget);vi.stubGlobal('crypto',{randomUUID:(()=>{let version=0;return()=>`drawer-edit-${++version}`;})()});
 recordDrawerHarness.active=true;recordDrawerHarness.contentNode=contentNode;
 RecordDrawer({title:'Invoice',fullHref:'/holdings/acme/finance/documents/invoices/1',children:null});
 for(const effect of recordDrawerHarness.effects)effect();
 const form=new DrawerElement({form:true}),field=new DrawerElement({parentForm:form}),inputEvent={target:field};
 const edit=()=>{contentNode.emit('input',inputEvent);windowTarget.emit('input',inputEvent);};
 edit();const original=form.getAttribute('data-erpx-edit-version');expect(original).toBe('drawer-edit-1');expect(recordDrawerHarness.states[2]).toBe(true);
 windowTarget.emit('erpx:record-command-saved',{type:'erpx:record-command-saved',detail:{form,formEditVersion:original}});expect(recordDrawerHarness.states[2]).toBe(false);
 edit();const newer=form.getAttribute('data-erpx-edit-version');expect(newer).toBe('drawer-edit-2');expect(recordDrawerHarness.states[2]).toBe(true);
 // An owner can update the DOM stamp while acknowledging its earlier request.
 // The drawer's retained local stamp must still identify the newer edit.
 form.setAttribute('data-erpx-edit-version',original!);
 windowTarget.emit('erpx:record-command-saved',{type:'erpx:record-command-saved',detail:{form,formEditVersion:original}});expect(recordDrawerHarness.states[2]).toBe(true);
 windowTarget.emit('erpx:record-command-saved',{type:'erpx:record-command-saved',detail:{form,formEditVersion:newer}});expect(recordDrawerHarness.states[2]).toBe(false);
});

it('keeps a newer edit dirty after a late acknowledgement in a mounted React RecordDrawer',async()=>{
 const stubs:Record<string,string>={
  "@erpx/platform-ui/components/workspace":'export function WorkspaceDetail({children}){return children;}',
  "@erpx/platform-ui/components/workspace-overlay":'export function useWorkspaceOverlay(){return {editors:0};}',
  '@erpx/records-ui/components/record-workspace':'export function useRecordWorkspace(){return {host:null};}',
  "@erpx/platform-shared-ui/lib/destination-search":'export function useSearchParams(){return {get:()=>null};}',
  "@erpx/platform-shared-ui/lib/destination-router":'export function useRouter(){return {push(){},pushPreservingQuery(){},replace(){},refresh(){},back(){}};}',
  "@erpx/platform-ui/components/dialog":'export function Dialog({children,title}){return <div role="dialog" aria-label={title}>{children}</div>;}',
  "@erpx/platform-ui/components/button":'export function Button({children,onClick,type="button"}){return <button type={type} onClick={onClick}>{children}</button>;}',
  '@erpx/platform-ui/components/record-context':'export function EmbeddedRecord({children}){return children;}',
  '@erpx/platform-ui/components/navigation-context':'export function NavigationLink({children,href,...rest}){return <a href={href} {...rest}>{children}</a>;} export function UiNavigationProvider({children}){return children;}',
  "@erpx/work-projection-ui/lib/context-switch":'export function registerUnsavedWork(){return ()=>{};}',
  "@erpx/records-ui/lib/record-drawer":'export function recordDrawerHref(){return "/record";} export function withoutRecordDrawer(){return "/list";}',
 };
 const bundle=await build({
  stdin:{sourcefile:'record-drawer-mounted-harness.tsx',loader:'tsx',resolveDir:process.cwd(),contents:`
   import {createElement as h,useEffect,useState} from 'react';
   import {createRoot} from 'react-dom/client';
   import {RecordDrawer} from './modules/records/ui/src/components/record-drawer';
   function RecordDrawerHarness(){
    const [generation,setGeneration]=useState(0);
    useEffect(()=>{const replace=()=>setGeneration(value=>value+1);window.addEventListener('test:replace-record-form',replace);return()=>window.removeEventListener('test:replace-record-form',replace);},[]);
    const input=h('input',{name:'note',defaultValue:'Saved value'});
    const form=h('form',{key:generation,'aria-label':'Record fields'},h('label',null,'Record note',input));
    return h(RecordDrawer,{title:'Record',fullHref:'/record/full'},form);
   }
   const root=createRoot(document.querySelector('#root')!);
   root.render(h(RecordDrawerHarness));
   Object.assign(window,{unmountRecordDrawer:()=>root.unmount()});
  `},
  bundle:true,write:false,platform:'browser',format:'iife',globalName:'RecordDrawerMountedHarness',target:'es2022',jsx:'automatic',loader:{'.css':'empty'},
  plugins:[{name:'record-drawer-mounted-boundary-stubs',setup(builder){
   builder.onResolve({filter:/^@(?:\/|erpx\/)/},args=>{if(args.path.endsWith('.css'))return undefined;if(!Object.hasOwn(stubs,args.path))throw new Error(`Missing RecordDrawer test boundary stub: ${args.path}`);return {path:args.path,namespace:'record-drawer-stub'};});
   builder.onResolve({filter:/^\.\//},args=>args.importer.endsWith('/modules/records/ui/src/components/record-drawer.tsx')&&Object.hasOwn(stubs,args.path)?{path:args.path,namespace:'record-drawer-stub'}:undefined);
   builder.onLoad({filter:/.*/,namespace:'record-drawer-stub'},args=>({contents:stubs[args.path]!,loader:'tsx',resolveDir:process.cwd()}));
  }}]
 });
 const server=createServer((_request,response)=>{response.writeHead(200,{'content-type':'text/html'});response.end('<!doctype html><html><body><div id="root"></div></body></html>');});
 await new Promise<void>((resolve,reject)=>{server.once('error',reject);server.listen(0,'127.0.0.1',resolve);});
 const address=server.address();if(!address||typeof address==='string')throw new Error('RecordDrawer browser harness did not acquire a loopback port.');
 let browser:Awaited<ReturnType<typeof chromium.launch>>|undefined;
 try{
  browser=await chromium.launch({headless:true});const page=await browser.newPage();await page.goto(`http://127.0.0.1:${address.port}`);await page.addScriptTag({content:bundle.outputFiles[0]!.text});
  const input=page.locator('input[name="note"]'),content=page.locator('[data-record-drawer-content]'),form=content.locator('form'),status=page.locator('.record-drawer-toolbar [role="status"]');
  await input.fill('Submitted value');await browserExpect(status).toHaveText('Unsaved changes');
  const submittedVersion=await form.getAttribute('data-erpx-edit-version');expect(submittedVersion).toBeTruthy();
  await input.fill('Newer local value');await browserExpect(status).toHaveText('Unsaved changes');
  const newerVersion=await form.getAttribute('data-erpx-edit-version');expect(newerVersion).toBeTruthy();expect(newerVersion).not.toBe(submittedVersion);
  await page.evaluate(version=>{const form=document.querySelector('[data-record-drawer-content] form')!;form.setAttribute('data-erpx-edit-version',String(version));window.dispatchEvent(new CustomEvent('erpx:record-command-saved',{detail:{form,formEditVersion:version}}));},submittedVersion);
  await browserExpect(status).toHaveText('Unsaved changes');await browserExpect(content).toHaveAttribute('data-record-dirty','true');await browserExpect(input).toHaveValue('Newer local value');
  const replaceForm=()=>page.evaluate(()=>window.dispatchEvent(new Event('test:replace-record-form')));
  await replaceForm();
  const retained=page.locator('[data-record-drawer-retained-draft]');await browserExpect(retained).toBeVisible();await browserExpect(retained.locator('output')).toHaveText('Newer local value');
  await input.fill('Newer local value');const replacementVersion=await form.getAttribute('data-erpx-edit-version');expect(replacementVersion).toBeTruthy();
  await page.evaluate(()=>document.querySelector('[data-record-drawer-content] form')!.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true})));
  await page.evaluate(version=>{const form=document.querySelector('[data-record-drawer-content] form')!;window.dispatchEvent(new CustomEvent('erpx:record-command-saved',{detail:{form,formEditVersion:version}}));},replacementVersion);
  await browserExpect(status).toHaveText('Unsaved changes');await browserExpect(content).toHaveAttribute('data-record-dirty','true');await browserExpect(retained.locator('output')).toHaveText('Newer local value');

  await page.reload();await page.addScriptTag({content:bundle.outputFiles[0]!.text});
  const reloadedInput=page.locator('input[name="note"]'),reloadedContent=page.locator('[data-record-drawer-content]'),reloadedForm=reloadedContent.locator('form'),reloadedStatus=page.locator('.record-drawer-toolbar [role="status"]');
  await reloadedInput.fill('A later retained value');await replaceForm();const reloadedRetained=page.locator('[data-record-drawer-retained-draft]');await browserExpect(reloadedRetained).toBeVisible();
  await reloadedInput.fill('A different submitted value');const differentVersion=await reloadedForm.getAttribute('data-erpx-edit-version');expect(differentVersion).toBeTruthy();
  await page.evaluate(()=>document.querySelector('[data-record-drawer-content] form')!.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true})));
  await page.evaluate(version=>{const form=document.querySelector('[data-record-drawer-content] form')!;window.dispatchEvent(new CustomEvent('erpx:record-command-saved',{detail:{form,formEditVersion:version}}));},differentVersion);
  await browserExpect(reloadedStatus).toHaveText('Unsaved changes');await browserExpect(reloadedContent).toHaveAttribute('data-record-dirty','true');await browserExpect(reloadedRetained.locator('output')).toHaveText('A later retained value');
 }finally{await browser?.close();await new Promise<void>((resolve,reject)=>server.close(error=>error?reject(error):resolve()));}
});
