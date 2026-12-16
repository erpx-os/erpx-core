import {createElement} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {afterEach,describe,expect,it,vi} from 'vitest';
import type {ProductNavigationScope} from '@erpx/work-projection-ui/lib/product-navigation';

const fixture=vi.hoisted(()=>({scope:{audience:'pos',holdingSlug:'ezze'} as ProductNavigationScope}));
vi.mock('@erpx/platform-workplace/components/product-link-context',()=>({useProductNavigationScope:()=>fixture.scope}));
import {FrontSignInHandoff} from '@erpx/platform-front/components/front-sign-in-handoff';
import {frontSignInReturnPath} from '@erpx/platform-runtime-ui/lib/holding-hosts';

afterEach(()=>{vi.unstubAllEnvs();fixture.scope={audience:'pos',holdingSlug:'ezze'};});
describe('POS login return on a registered Holding',()=>{
 it('returns the actual sign-in link to the branch sale URL',()=>{
  const html=renderToStaticMarkup(createElement(FrontSignInHandoff,{next:'/ezze/ezze/branches/main/sale?company=ezze'}));
  const href=/href="([^"]+)"/.exec(html)![1].replaceAll('&amp;','&');
  expect(new URL(href,'https://ezze-dev.jesadakorn.com').searchParams.get('next')).toBe('/main/pos/sale?company=ezze');
 });
 it('preserves Company selection, sale identity and daily tab in the return',()=>{
  expect(frontSignInReturnPath('/ezze/ezze/holding/sale?company=ezze&sale=receipt-1&tab=history','pos','ezze-dev.jesadakorn.com')).toBe('/pos/sale?company=ezze&sale=receipt-1&tab=history');
 });
 it('maps internal Front routes and department locations to their owned public paths',()=>{
  expect(frontSignInReturnPath('/front/ezze/ezze/pos/branches/main/departments/kitchen/kitchen','pos','ezze-dev.jesadakorn.com')).toBe('/main/kitchen/pos/kitchen');
  expect(frontSignInReturnPath('/ezze/ezze/departments/service/history','pos','ezze-dev.jesadakorn.com')).toBe('/departments/service/pos/history');
 });
 it('uses the configured Company address routing when enabled',()=>{
  vi.stubEnv('ERPX_COMPANY_ADDRESS_ROUTING','ezze');
  vi.stubEnv('NEXT_PUBLIC_ERPX_COMPANY_ADDRESS_ROUTING','ezze');
  expect(frontSignInReturnPath('/ezze/ezze/branches/main/sale?company=ezze','pos','ezze-dev.jesadakorn.com')).toBe('/ezze/main/pos/sale');
 });
 it('keeps existing public paths and non-Holding Front hosts unchanged',()=>{
  expect(frontSignInReturnPath('/main/pos/sale?company=ezze','pos','ezze-dev.jesadakorn.com')).toBe('/main/pos/sale?company=ezze');
  expect(frontSignInReturnPath('/ezze/ezze/branches/main/sale','pos','dev-pos.jesadakorn.com')).toBe('/ezze/ezze/branches/main/sale');
  fixture.scope={audience:'pos'};
  const html=renderToStaticMarkup(createElement(FrontSignInHandoff,{next:'/ezze/ezze/branches/main/sale'}));
  expect(html).toContain(encodeURIComponent('/ezze/ezze/branches/main/sale'));
 });
 it('does not remap another Holding or an unregistered host into the current Holding',()=>{
  const next='/acme/company/branches/main/sale';
  expect(frontSignInReturnPath(next,'pos','ezze-dev.jesadakorn.com')).toBe(next);
  expect(frontSignInReturnPath(next,'pos','acme.jesadakorn.com.evil.example')).toBe(next);
 });
});
