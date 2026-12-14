import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// idx171 retirement (packet r12w78, rehearsal r13w09): TS handler, portal app
// shim and package export deleted; native preview router owns the wire.
// Mirrors the booking shape in
// tests/unit/pms/native-public-booking-route-gone.test.ts (commit 9ce91db1c9).
// Active asserts encode decision D-gw(a): gatewayEntries stays [] and the
// code branches in both gateway runtimes are the pin (retired idx172 shape).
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

  it('removes the product package export for the deleted handler', () => {
    const pkg = JSON.parse(read('products/portal/ui/package.json')) as {
      exports: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty(
      './routes/api/customer-portal/[holdingSlug]/tickets/[bindingId]/files/[linkId]/content/route',
    );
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

  // D-gw(b) only (booking idx139 style): enable this case only if the lead
  // flips idx171 with four native-api-paths.json pins plus matching
  // gatewayEntries instead of the recommended D-gw(a) empty list. Under
  // D-gw(a) the pin is the code branches asserted above; do not enable.
  // it('keeps the four paths-file pins for the preview path', () => {
  //   const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
  //     platform: { host: string; method: string; path: string }[];
  //   };
  //   for (const host of [
  //     'acme.jesadakorn.com',
  //     'northstar.jesadakorn.com',
  //     'admin.jesadakorn.com',
  //     'ezze-dev.jesadakorn.com',
  //   ]) {
  //     expect(gateway.platform).toContainEqual({
  //       host,
  //       method: 'GET',
  //       path: '/api/customer-portal/{holdingSlug}/tickets/{bindingId}/files/{linkId}/content',
  //     });
  //   }
  // });
});
