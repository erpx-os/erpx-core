import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

// Landed with the idx0 deletion commit: the finance sales catch-all is
// native-owned in Rust (sales workspace + journal-detail routers); the TS
// handler and finance/sales app re-exports are gone. SSR presenters keep
// using the retained server adapter (separate follow-on), never this route.

const file = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(file(p), 'utf8');
const handler = 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/sales/[[...path]]/route.ts';

describe('finance sales route-gone (native-owned)', () => {
  it('deletes the TS handler, both app re-exports, and the package export', () => {
    expect(existsSync(file(handler)), handler).toBe(false);
    for (const app of ['finance', 'sales']) {
      const reExport = `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/finance/sales/[[...path]]/route.ts`;
      expect(existsSync(file(reExport)), reExport).toBe(false);
    }
    const pkg = JSON.parse(read('platform/workplace/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/finance/sales/[[...path]]/route']).toBeUndefined();
  });

  it('pins all nine finance sales operations on every holding host', () => {
    const cfg = loadNativeApiPaths(file('scripts/local/native-api-paths.json'));
    for (const e of [
      { method: 'GET', path: 'finance/sales' },
      { method: 'GET', path: 'finance/sales/invoices' },
      { method: 'POST', path: 'finance/sales/invoices' },
      { method: 'GET', path: 'finance/sales/defaults' },
      { method: 'POST', path: 'finance/sales/defaults' },
      { method: 'POST', path: 'finance/sales/defaults/{id}/decide' },
      { method: 'GET', path: 'finance/sales/receipts/{id}' },
      { method: 'GET', path: 'finance/sales/receipts/{id}/export' },
      { method: 'POST', path: 'finance/sales/receipts/{id}/issue' },
    ]) expect(cfg.holdingPaths).toContainEqual(e);
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/finance/sales`;
      expect(nativeApiPath(env, base, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/invoices`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/invoices`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/defaults`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/defaults`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/defaults/d1/decide`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/receipts/r1`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/receipts/r1/export`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/receipts/r1/issue`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, base, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });

  it('keeps the Rust owner routes verbatim', () => {
    expect(read('modules/finance/server/src/adapters/sales_workspace_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/sales"');
    const http = read('platform/composition/src/finance_journal_detail_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/invoices"');
    expect(http).toContain('get(sales_invoice_list::<C>).post(create_sales_invoice::<C>)');
    expect(http).toContain('get(sales_defaults_workspace::<C>).post(prepare_sales_defaults::<C>)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/defaults/{id}/decide"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}/export"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}/issue"');
    expect(http).toContain('post(issue_sales_receipt::<C>)');
  });
});
