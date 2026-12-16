import {describe,expect,it} from 'vitest';
import {existsSync,readFileSync} from 'node:fs';
const read=(path:string)=>readFileSync(new URL(path,import.meta.url),'utf8');
describe('customer-portal attachments TS route retired to native',()=>{
 it('removes the TS route and transport client',()=>{
  expect(existsSync(new URL('../../../products/portal/ui/src/routes/api/customer-portal/[holdingSlug]/attachments/[[...path]]/route.ts',import.meta.url))).toBe(false);
  expect(existsSync(new URL('../../../products/portal/ui/src/routes/api/customer-portal/[holdingSlug]/attachments/native-portal.ts',import.meta.url))).toBe(false);
 });
 it('pins the exact eight native arms, guards, gateway entries and PDA mount',()=>{
  const http=read('../../../modules/customer-360/server/src/adapters/portal_attachments_http.rs');
  for(const route of [
   '/api/customer-portal/{holding_slug}/attachments/shared/{link_id}/content',
   '/api/customer-portal/{holding_slug}/attachments/attachment-sets',
   '/api/customer-portal/{holding_slug}/attachments/attachment-sets/{set_id}/files',
   '/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/status',
   '/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/content',
   '/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/withdraw',
   '/api/customer-portal/{holding_slug}/attachments/uploads/{upload_id}/content',
  ])expect(http).toContain(`"${route}"`);
  expect(http).toContain('CUSTOMER_PORTAL_ATTACHMENT_PURPOSE');
  expect(http).toContain('CUSTOMER_PORTAL_PREVIEW_ONLY');
  expect(http).toContain('variant != "preview"');
  const domain=read('../../../modules/customer-360/server/src/domain/portal_attachments.rs');
  expect(domain).toContain('customer_support_evidence');
  expect(domain).toContain('customer_access_binding');
  expect(domain).toContain('JSON_BODY_LIMIT: usize = 32 * 1024');
  expect(domain).toContain('UPLOAD_MAX_BYTES: usize = 10 * 1024 * 1024');
  expect(domain).toContain('valid_command_key');
  const pins=read('../../../scripts/local/native-api-paths.json');
  for(const pin of [
   '/api/customer-portal/{holdingSlug}/attachments/shared/{linkId}/content',
   '/api/customer-portal/{holdingSlug}/attachments/attachment-sets',
   '/api/customer-portal/{holdingSlug}/attachments/attachment-sets/{setId}/files',
   '/api/customer-portal/{holdingSlug}/attachments/attachment-links/{linkId}/status',
   '/api/customer-portal/{holdingSlug}/attachments/attachment-links/{linkId}/content',
   '/api/customer-portal/{holdingSlug}/attachments/attachment-links/{linkId}/withdraw',
   '/api/customer-portal/{holdingSlug}/attachments/uploads/{uploadId}/content',
  ])expect(pins).toContain(`"path": "${pin}"`);
  const pda=read('../../../platform/composition/src/private_development_api.rs');
  expect(pda).toContain('customer_portal_attachments_http_router');
 });
});
