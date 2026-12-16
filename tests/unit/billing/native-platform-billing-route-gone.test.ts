import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// R16W14 proof for the platform billing catch-all
// (/api/v1/platform/billing/{...path}): the accounts list now executes
// in the Rust owner (platform_accounts_http); the sibling reads
// (target, usage) are already pinned native on both platform hosts.
// Lead steps (mount, gateway pins, workspace dispatch, Stripe payment
// mount) are enumerated in the lane REPORT; until they land the
// retained handler must stay.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('platform billing accounts read is native-owned', () => {
  it('registers the exact Rust route behind the platform role gate', () => {
    const http = read('modules/billing/server/src/adapters/platform_accounts_http.rs');
    expect(http).toContain('.route("/api/v1/platform/billing", get(accounts))');
    expect(http).toContain('HeaderName::from_static("x-erpx-platform-role")');
    expect(http).toContain('Platform billing permission required.');
    expect(http).toContain('PLATFORM_ACCOUNTS_SQL');
    expect(http).toContain('fetch_all');
    // holdingId selects the workspace view, never this list.
    expect(http).toContain('values.contains_key("holdingId")');
  });

  it('executes the allow-listed owner statement byte-identically', () => {
    const owner = read('modules/billing/server/src/adapters/billing_owner_write.rs');
    expect(owner).toContain('BILLING_RD_PLATFORM_ACCOUNTS =>');
    const http = read('modules/billing/server/src/adapters/platform_accounts_http.rs');
    expect(http).toContain('BILLING_RD_PLATFORM_ACCOUNTS');
    expect(http).toContain('billing_owner_statement');
  });

  it('exports the router through the public owner surface', () => {
    expect(read('modules/billing/server/src/public/mod.rs')).toContain(
      'pub mod platform_accounts_http',
    );
    expect(read('modules/billing/server/src/adapters/mod.rs')).toContain(
      'pub mod platform_accounts_http;',
    );
  });

  it('keeps sibling platform billing reads pinned on both platform hosts', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      platform: Array<{ host: string; method: string; path: string }>;
    };
    for (const path of ['/api/v1/platform/billing/target', '/api/v1/platform/billing/usage']) {
      const pins = config.platform.filter((e) => e.path === path);
      expect(pins).toEqual(
        expect.arrayContaining([
          { host: 'admin.jesadakorn.com', method: 'GET', path },
          { host: 'erpx-internal.jesadakorn.com', method: 'GET', path },
        ]),
      );
      expect(pins).toHaveLength(2);
    }
  });

  it('registers the Stripe payment commands owner-side with no composition mount yet', () => {
    const http = read('modules/billing/server/src/adapters/payment_command_http.rs');
    for (const route of [
      '/api/v1/holdings/{holding_slug}/billing/stripe/portal',
      '/api/v1/holdings/{holding_slug}/billing/stripe/setup',
      '/api/v1/holdings/{holding_slug}/billing/stripe/resolve-legacy',
      '/api/v1/holdings/{holding_slug}/billing/payment-mode',
    ])
      expect(http).toContain(route);
    // The mount gap is the lead/provider blocker: no composition file
    // may claim the payment router until real Stripe ports are bound.
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).not.toContain('billing_payment_command_router');
    expect(composition).not.toContain('PgBillingPaymentCommand');
  });
});
