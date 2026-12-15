import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r16w03 POS host-webhook cutover: POST
// /api/pos/stripe/webhook is native-owned in Rust (pos owner host
// webhook router, composition-mounted in private_development_api;
// route lookup + accept backend in pos_stripe.rs). Waiver
// (register): legacy `event` job drain owner post-cutover undecided.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('pos stripe webhook route is retired native', () => {
  it('has no Next handler and no app re-export', () => {
    expect(existsSync(resolve(root, 'modules/pos/ui/src/routes/api/pos/stripe/webhook/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/pos/src/app/api/pos/stripe/webhook/route.ts'))).toBe(false);
    expect(read('modules/pos/server/src/public/pos-stripe.ts')).not.toContain('posStripeWebhook');
    expect(read('modules/pos/server/src/adapters/pos-stripe.ts')).not.toContain('export function posStripeWebhook');
  });

  it('serves the host webhook from the owner router behind the native boundary', () => {
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('pos_stripe_host_webhook_router(');
    expect(pda).toContain('PosStripeHostWebhookService');
    const compose = read('platform/composition/src/pos_stripe.rs');
    expect(compose).toContain('PosStripeHostRouteService');
    expect(compose).toContain('accept_host_webhook');
    expect(compose).toContain('pos_stripe_routes');
  });

  it('routes the webhook to native by the exact hostless gateway entry', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      platform: Array<{ method: string; path: string }>;
    };
    const pins = config.platform.filter((entry) => entry.path === '/api/pos/stripe/webhook');
    expect(pins).toHaveLength(4);
    for (const entry of pins) expect(entry.method).toBe('POST');
  });
});
