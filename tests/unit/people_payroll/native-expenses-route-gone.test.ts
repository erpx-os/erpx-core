import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const file = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(file(p), 'utf8');
const gone = [
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/expenses/[[...path]]/route.ts',
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/expenses/preview/route.ts',
  'apps/finance/src/app/api/v1/holdings/[holdingSlug]/expenses/[[...path]]/route.ts',
  'apps/finance/src/app/api/v1/holdings/[holdingSlug]/expenses/preview/route.ts',
  'apps/launcher/src/app/api/v1/holdings/[holdingSlug]/expenses/[[...path]]/route.ts',
  'apps/launcher/src/app/api/v1/holdings/[holdingSlug]/expenses/preview/route.ts',
];

describe('L02 expenses routes-gone (native-owned)', () => {
  it('deletes the TS handlers, shims, and workplace exports', () => {
    for (const p of gone) expect(existsSync(file(p)), p).toBe(false);
    const pkg = JSON.parse(read('platform/workplace/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/expenses/[[...path]]/route']).toBeUndefined();
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/expenses/preview/route']).toBeUndefined();
  });

  it('pins expenses shapes and preview on every holding host', () => {
    const cfg = loadNativeApiPaths(file('scripts/local/native-api-paths.json'));
    for (const [method, path] of [
      ['GET', 'expenses'],
      ['POST', 'expenses'],
      ['POST', 'expenses/{id}/post'],
      ['POST', 'expenses/{id}/reverse'],
      ['POST', 'expenses/preview'],
    ] as const) {
      expect(cfg.holdingPaths).toContainEqual({ method, path });
    }
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/expenses`;
      expect(nativeApiPath(env, base, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/expense-1/post`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/preview`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'DELETE')).toBe(false);
      expect(nativeApiPath(env, base, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });


  it('deletes the TS defining modules and exports (idx13 Tier B)', () => {
    expect(existsSync(file('modules/people-payroll/server/src/adapters/expenses.ts'))).toBe(false);
    expect(existsSync(file('modules/people-payroll/server/src/public/expenses.ts'))).toBe(false);
    const pkg = JSON.parse(read('modules/people-payroll/server/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.['./adapters/expenses']).toBeUndefined();
    expect(pkg.exports?.['./public/expenses']).toBeUndefined();
    expect(read('scripts/architecture/workspace-app-routes.json')).not.toContain(
      'expenses/[[...path]]/route.ts',
    );
  });

  it('keeps the exact Rust routes and composition mounts', () => {
    const http = read('modules/people-payroll/server/src/adapters/native_r3_expenses/http.rs');
    expect(http).toContain('pub fn router(');
    const mount = read('platform/composition/src/expenses_r3.rs');
    expect(mount).toContain('native_r3_expenses');
    expect(mount).toContain('PgExpensePreviewRoute');
  });
});
