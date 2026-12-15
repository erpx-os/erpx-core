import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

// Owner-local parity for POST /api/pos/stripe/webhook (lane r16w03).
// The host-routed ingress and the legacy event accept live in the POS
// owner (`erpx-pos-server`); composition mount, gateway pin and TS
// deletion are lead steps (see .scratch/dev/lanes/r16w03/REPORT.md).
// Assertions here cover owner truths only and stay green pre-integration.

const read = (file: string) =>
  readFileSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)), 'utf8');

describe('POS host Stripe webhook owner parity', () => {
  it('owns the exact top-level path behind the public stripe barrel', () => {
    const http = read('modules/pos/server/src/adapters/stripe_host_webhook.rs');
    expect(http).toContain('pub const HOST_WEBHOOK_PATH: &str = "/api/pos/stripe/webhook";');
    expect(http).toContain('pub fn pos_stripe_host_webhook_router');
    expect(http).toContain('.route(HOST_WEBHOOK_PATH, post(webhook))');
    const barrel = read('modules/pos/server/src/public/stripe.rs');
    expect(barrel).toContain('pos_stripe_host_webhook_router');
    expect(barrel).toContain('HostStripeWebhookTarget');
    expect(barrel).toContain('StripeAccountRoutePort');
  });

  it('mirrors TS signature, mode and body-limit rejection codes', () => {
    const http = read('modules/pos/server/src/adapters/stripe_host_webhook.rs');
    expect(http).toContain('pub const MAX_HOST_WEBHOOK_BODY: usize = 1_000_000;');
    expect(http).toContain('"POS_WEBHOOK_SIGNATURE"');
    expect(http).toContain('"POS_WEBHOOK_MODE"');
    expect(http).toContain('"POS_WEBHOOK_HOLDING_MISMATCH"');
    expect(http).toContain('"POS_NATIVE_PROVIDER_REQUIRED"');
    expect(http).toContain('verify_stripe_webhook_with_limit');
  });

  it('accepts the signed event with the retained legacy SQL and job', () => {
    const pg = read('modules/pos/server/src/adapters/stripe.rs');
    expect(pg).toContain('pub async fn accept_host_webhook');
    expect(pg).toContain(
      'INSERT INTO pos_stripe_events(id,account_id,livemode,company_id,event_type,payload_json,received_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(id) DO NOTHING',
    );
    expect(pg).toContain(
      'UPDATE pos_stripe_events SET provider_created_at=COALESCE(provider_created_at,$1) WHERE id=$2',
    );
    expect(pg).toContain(
      "INSERT INTO pos_jobs(id,company_id,kind,record_id,payload_json,created_at) VALUES($1,$2,'event',$3,'{}',$4) ON CONFLICT(kind,record_id) DO NOTHING",
    );
  });
});
