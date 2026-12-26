import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, it } from 'vitest';
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const HTTP = 'modules/legal/server/src/adapters/native_r3_legal_portal/http.rs';
const COMPOSITION = 'platform/composition/src/private_development_api.rs';
const GATEWAY = 'scripts/local/native-api-paths.json';
it('retires the TS portal command route and bridge behind the native router', () => {
  for (const file of [
    'products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/[[...path]]/route.ts',
    'products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/native-portal.ts',
    'apps/legal-portal/src/app/api/legal-portal/[holdingSlug]/[[...path]]/route.ts',
  ]) expect(existsSync(resolve(root, file)), file).toBe(false);
  const http = read(HTTP);
  expect(http).toContain('"/api/legal-portal/{holding_slug}"');
  expect(http).toContain('post(command)');
  expect(read(COMPOSITION)).toContain('native_r3_legal_portal::router_with_snapshot(');
});
it('keeps the native origin and command-key guards', () => {
  const http = read(HTTP);
  expect(http).toContain('"ORIGIN_FORBIDDEN"');
  expect(http).toContain('"COMMAND_KEY_REQUIRED"');
});
it('pins the command gateway entries on every Holding host', () => {
  const pins = (JSON.parse(read(GATEWAY)) as { platform: Array<{ host: string; method: string; path: string }> }).platform.filter((entry) => entry.path.startsWith('/api/legal-portal'));
  for (const host of ['acme.jesadakorn.com', 'northstar.jesadakorn.com', 'admin.jesadakorn.com', 'ezze-dev.jesadakorn.com'])
    expect(pins).toContainEqual({ host, method: 'POST', path: '/api/legal-portal/{holdingSlug}' });
});
