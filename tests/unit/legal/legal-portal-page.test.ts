import {existsSync,readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {describe,expect,it} from 'vitest';
const root=resolve(__dirname,'../../..');
const read=(path:string)=>readFileSync(resolve(root,path),'utf8');
const gone=[
 'products/legal-portal/ui/src/routes/legal-portal/[holdingSlug]/page.tsx',
 'products/legal-portal/ui/package.json',
 'apps/legal-portal/src/app/legal-portal/[holdingSlug]/page.tsx',
 'apps/legal-portal',
];
describe('legal portal page (Dioxus-owned)',()=>{
 it('retires the TypeScript legal portal pages and app',()=>{
  for(const file of gone)expect(existsSync(resolve(root,file)),file).toBe(false);
 });
 it('keeps the Dioxus legal portal crate and launcher standalone entry',()=>{
  expect(existsSync(resolve(root,'products/legal-portal/ui-dioxus/src/lib.rs'))).toBe(true);
  expect(read('apps/launcher/src/customer.rs')).toContain('pub fn CustomerStandalone');
  expect(read('apps/launcher/src/customer.rs')).toContain('LegalPortalEntry');
 });
});
const HTTP='modules/legal/server/src/adapters/native_r3_legal_portal/http.rs';
const DOMAIN='modules/legal/server/src/adapters/native_r3_legal_portal/domain.rs';
const CONTINUATION='modules/legal/server/src/adapters/legal_enrollment_continuation_http.rs';
it('retires the TS portal bridge and catch-all route with no app re-exports',()=>{
 for(const file of ['products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/native-portal.ts','products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/[[...path]]/route.ts','apps/legal-portal/src/app/api/legal-portal/[holdingSlug]/[[...path]]/route.ts'])expect(existsSync(resolve(root,file)),file).toBe(false);
});
it('native portal detail serves the exact route, disables signing and maps the unavailable share',()=>{
 const http=read(HTTP);
 expect(http).toContain('"/api/legal-portal/{holding_slug}/{share_id}"');expect(http).toContain('get(detail).post(unknown_portal)');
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
