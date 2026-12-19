import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, it } from 'vitest';
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const HTTP = 'modules/legal/server/src/adapters/native_r3_legal_portal/http.rs';
const GATEWAY = 'scripts/local/native-api-paths.json';
it('retires the TS portal upload route, bridge and upload-request chain', async () => {
  for (const file of [
    'products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/[[...path]]/route.ts',
    'products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/native-portal.ts',
    'apps/legal-portal/src/app/api/legal-portal/[holdingSlug]/[[...path]]/route.ts',
    'modules/legal/server/src/adapters/portal-upload-request.ts',
    'modules/legal/server/src/public/portal-upload-request.ts',
  ]) expect(existsSync(resolve(root, file)), file).toBe(false);
  const portal = await import('@erpx/legal-server/adapters/legal/portal');
  expect(portal).not.toHaveProperty('portalUploadRecovery');
});
it('serves the native upload route with the bounded-body guard', () => {
  const http = read(HTTP);
  expect(http).toContain('"/api/legal-portal/{holding_slug}/{share_id}/upload"');
  expect(http).toContain('post(upload)');
  expect(http).toContain('"BODY_TOO_LARGE"');
  expect(http).toContain('"Request exceeds 10240 KB."');
});
it('pins the upload gateway entries on every Holding host', () => {
  const pins = (JSON.parse(read(GATEWAY)) as { platform: Array<{ host: string; method: string; path: string }> }).platform.filter((entry) => entry.path.startsWith('/api/legal-portal'));
  for (const host of ['acme.jesadakorn.com', 'northstar.jesadakorn.com', 'admin.jesadakorn.com', 'ezze-dev.jesadakorn.com'])
    expect(pins).toContainEqual({ host, method: 'POST', path: '/api/legal-portal/{holdingSlug}/{shareId}/upload' });
});
