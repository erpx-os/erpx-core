import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routes = [
  'products/portal/ui/src/routes/api/customer-portal/[holdingSlug]/tickets/[bindingId]/files/[linkId]/content/route.ts',
  'apps/portal/src/app/api/customer-portal/[holdingSlug]/tickets/[bindingId]/files/[linkId]/content/route.ts',
];
const routeLiteral =
  '"/api/customer-portal/{holding_slug}/tickets/{binding_id}/files/{link_id}/content"';

describe('portal ticket-file preview routes gone (native-owned)', () => {
  it('deletes the product handler and the portal app copy', () => {
    expect(routes).toHaveLength(2);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('removes the product package for the deleted handler', () => {
    expect(existsSync(resolve(root, 'products/portal/ui/package.json'))).toBe(false);
  });

  it('keeps the native preview router, composition mount/unit and gateway code branches', () => {
    const http = read('modules/files/server/src/adapters/portal_attachment_http.rs');
    expect(http).toContain('pub fn portal_attachment_preview_http_router(');
    expect(http).toContain(routeLiteral);
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('portal_attachment_preview_http_router(');
    expect(mounts).toContain('with_customer_ticket_preview(');
    const files = read('platform/composition/src/files.rs');
    expect(files).toContain('portal_support_ticket_preview');
    expect(files).toContain('CustomerTicketPreviewConfiguration');
    expect(read('scripts/local/native-cutover-routes.ts')).toContain(
      'export function portalTicketFilePreviewSlug',
    );
    expect(read('scripts/local/workspace-gateway-runtime.ts')).toContain(
      'portalTicketFilePreviewSlug(portalUrl)',
    );
    expect(read('scripts/local/compiled-workspace-gateway.ts')).toContain(
      'portalTicketFilePreviewSlug(actionPath)',
    );
  });
});
