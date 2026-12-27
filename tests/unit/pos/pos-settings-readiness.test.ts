import {createElement,Fragment,type ReactNode} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {createRequire} from 'node:module';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {expect,it,vi} from 'vitest';
import type {PosWorkspace} from '@erpx/pos-server/public/pos';

const tag=(name:string)=>function ReadinessFixtureElement({children,...props}:{children?:ReactNode;[key:string]:unknown}){return createElement(name,{'aria-label':props['aria-label'],href:props.href as string|undefined},children);};
vi.mock('@erpx/platform-ui/components/foundation',()=>({Card:({children}:{children?:ReactNode})=>createElement('section',null,children),Badge:({children}:{children?:ReactNode})=>createElement('span',null,children),ActionLink:({children,href}:{children?:ReactNode;href:string})=>createElement('a',{href},children)}));
vi.mock('@erpx/platform-ui/components/navigation-context',()=>({NavigationLink:({children,href}:{children?:ReactNode;href:string})=>createElement('a',{href},children)}));
vi.mock('@erpx/platform-workplace/components/workspace-link',()=>({default:({children,href}:{children?:ReactNode;href:string})=>createElement('a',{href},children)}));
vi.mock('@erpx/work-projection-ui/lib/destination-registry',()=>({canonicalUiHref:(value:string)=>value}));
vi.mock('@erpx/platform-front/components/front-language',()=>({FrontLocalizedTree:({children}:{children:ReactNode})=>createElement(Fragment,null,children),useFrontLanguage:()=> 'en'}));
vi.mock('@erpx/platform-shared-ui/lib/front-language',()=>({frontText:(value:string)=>value}));
vi.mock('next/dynamic',()=>({default:()=>()=>null}));
import {StandardPosBackofficeReadinessScreen} from '../../../modules/pos/ui/src/components/standard-pos-backoffice-readiness';
import {BackofficePosConsoleReadinessScreen} from '../../../modules/pos/ui/src/components/pos-backoffice-readiness-screen';
import {BackofficePosConsoleSettingsScreen} from '../../../modules/pos/ui/src/components/pos-backoffice-settings-screen';

type Shift={id:string;register_id:string;state:'open'|'closed'|'reviewed'};
const require=createRequire(import.meta.url);
const typescript=require('typescript') as typeof import('typescript');
function fixture(shifts:Shift[],hotel=false,branchId:string|null=null):PosWorkspace{
 const result:Record<string,unknown>={companyId:'ezze-co',branchId,userId:'owner',companyName:'Ezze',currency:'USD',settings:{enabled:true,currency:'USD',timezone:'America/Los_Angeles',version:1},permissions:{'pos.configure':true,'pos.payments.configure':true},purchases:null,registers:[{id:'register',active:true}],products:[{id:'rice',name:'White rice',sku:'EZZE-RICE'}],shifts,hotelLinks:hotel?[{id:'hotel'}]:[]};
 for(const key of ['warehouses','tables','sales','lines','payments','transferEvidence','roomChargeStays','kitchen','refunds','cashMovements','stock','jobs','reports','paymentMix','bankTransactions','customers','branches','dayCloses','accounts','charts','bankAccounts','settlements'])result[key]=[];
 for(const key of ['sale','receipt','salesPage','roomCharge','frontSetup','frontReady','commerce','connection','settlementConnection','taxDocumentInvoiceId'])result[key]=null;
 return result as unknown as PosWorkspace;
}
/** Render each public console with its real state assembly and readiness/settings
 * screens. Controller I/O is an explicit fixture; no owner state is synthesized. */
function render(standard:boolean,data:PosWorkspace,loadedTab='settings'){
 const file=standard?'standard-pos-backoffice-console.tsx':'pos-backoffice-console.tsx';
 const source=readFileSync(resolve('modules/pos/ui/src/components',file),'utf8');
 const compiled=typescript.transpileModule(source,{compilerOptions:{target:typescript.ScriptTarget.ES2022,module:typescript.ModuleKind.CommonJS,jsx:typescript.JsxEmit.ReactJSX,esModuleInterop:false}}).outputText;
 const send=vi.fn();
 const controller={data,tab:'settings',loadedTab,registerId:'register',searchParams:new URLSearchParams(),language:'en',tr:(v:string)=>v,online:true,busy:false,error:'',notice:'',printing:false,search:'',category:'',paymentMethod:'cash',pendingCommand:null,api:'/api/pos',currency:'USD',send};
 const ports=(path:string):unknown=>{
  if(path==='react/jsx-runtime')return require(path);
  if(path==='next/dynamic')return {default:(load:()=>unknown)=>{
   const route=load.toString();
   if(route.includes('readiness'))return standard?StandardPosBackofficeReadinessScreen:BackofficePosConsoleReadinessScreen;
   if(route.includes('backoffice-settings-screen'))return BackofficePosConsoleSettingsScreen;
   return ()=>null;
  }};
  if(path==='next/navigation')return {usePathname:()=>'/pos/settings'};
  if(path.endsWith('/product-link-context'))return {useProductPathname:()=>'/pos/settings',useProductNavigationScope:()=>({holdingSlug:undefined})};
  if(path.endsWith('/pos-controller'))return {usePosController:()=>controller};
  if(path.endsWith('/destination-registry'))return {canonicalUiHref:(v:string)=>v};
  if(path.endsWith('/receipt-route'))return {posReceiptHref:()=>'/receipt'};
  if(path.endsWith('/foundation'))return {Badge:tag('span'),Button:tag('button'),Card:tag('section'),Field:tag('div'),TextInput:tag('input')};
  if(path.endsWith('/primitives'))return {PageHeader:()=>null};
  if(path.endsWith('/form-disclosure'))return {FormDisclosure:()=>null};
  if(path.endsWith('/feature-page'))return {WidgetGrid:({pageKey,children}:{pageKey?:string;children?:ReactNode})=>createElement('div',{'data-widget-page-key':pageKey},children)};
  if(path.endsWith('/front-language'))return path.includes('platform-front')?{FrontLocalizedTree:tag('div'),useFrontLanguage:()=> 'en'}:{frontText:(v:string)=>v};
  if(path.endsWith('/module-menu'))return {posMenu:()=>[]};
  if(path.endsWith('/module-tiles'))return {ModuleTiles:()=>null};
  if(path.endsWith('/pos-package-notice'))return {PosPackageNotice:()=>null};
  if(path.endsWith('/pos-record-detail'))return {PosRecordDetail:()=>null};
  if(path.endsWith('/record-drawer'))return {RecordDrawer:tag('div')};
  if(path.endsWith('/standard-pos-backoffice-navigation'))return {StandardPosBackofficeNavigation:()=>null};
  if(path.endsWith('/pos-backoffice-navigation'))return {BackofficePosConsoleNavigation:()=>null};
  if(path.endsWith('.module.css'))return {default:new Proxy({},{get:(_,key)=>String(key)})};
  throw Error('Unexpected console import '+path);
 };
 const vm={exports:{} as Record<string,unknown>};
 new Function('require','module','exports',compiled)(ports,vm,vm.exports);
 const Console=vm.exports[standard?'StandardBackofficePosConsole':'BackofficePosConsole'] as (props:Record<string,unknown>)=>ReactNode;
 const html=renderToStaticMarkup(createElement(Console,{initial:data,base:'/holdings/ezze',initialTab:'settings'}));
 expect(send).not.toHaveBeenCalled();
 return html;
}
it.each([true,false])('empty operational projection stays unknown in the public console; standard=%s',standard=>{
 const html=render(standard,fixture([]));
 expect(html).toContain('data-widget-page-key="pos-settings"');expect(html).toContain('Ready to sell');expect(html).not.toContain('Open cash session');expect(html).not.toContain('to prepare');
 expect(html).not.toContain('Hotel + Restaurant Setup');expect(html).toContain('Company Stripe · card and QR payments');
});
it.each([true,false])('only actual selected-register shift facts determine readiness; standard=%s',standard=>{
 const open:Shift={id:'active',register_id:'register',state:'open'};
 const closed:Shift={id:'old',register_id:'register',state:'closed'};
 expect(render(standard,fixture([open,closed]))).toContain('Open cash session');
 expect(render(standard,fixture([open,closed]))).not.toContain('1 to prepare');
 expect(render(standard,fixture([closed]))).toContain('1 to prepare');
 expect(render(standard,fixture([{...closed,state:'reviewed'}]))).toContain('1 to prepare');
 expect(render(standard,fixture([{...closed,register_id:'other'}]))).not.toContain('Open cash session');
 expect(render(standard,fixture([open]),'reports')).not.toContain('Open cash session');
});
it.each([true,false])('hotel setup remains available only for a linked Company; standard=%s',standard=>{
 expect(render(standard,fixture([],true))).toContain('Hotel + Restaurant Setup');
 expect(render(standard,fixture([],true,'branch'))).not.toContain('Hotel + Restaurant Setup');
});
