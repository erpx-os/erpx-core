import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const read = (file: string) =>
  readFileSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)), 'utf8');
const exists = (file: string) =>
  existsSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)));

const route = 'modules/pms/ui/src/routes/api/v1/holdings/[holdingSlug]/pms/stripe-payments/route.ts';
const compat = 'apps/compat/src/app/api/v1/holdings/[holdingSlug]/pms/stripe-payments/route.ts';
const pms = 'apps/pms/src/app/api/v1/holdings/[holdingSlug]/pms/stripe-payments/route.ts';

describe('PromptPay payment-status Next route retirement', () => {
  it('removes only the status GET from the shared handler and both app stubs', () => {
    const source = read(route);
    expect(source).not.toContain('export async function GET');
    expect(source).not.toContain('nativePaymentStatus');
    expect(source).toContain('export async function POST');
    expect(source).toContain('createPmsStripePayment');
    expect(exists(compat), compat).toBe(false);
    expect(exists(pms), pms).toBe(false);
    expect(read('platform/composition/src/private_development_api.rs')).toContain(
      'erpx_pms_server::public::payment_status::pms_payment_status_router(',
    );
    expect(read('modules/pms/server/src/adapters/payment_status_http.rs')).toContain(
      '"/api/v1/holdings/{holding_slug}/pms/stripe-payments"',
    );
  });

  it('executes PMS SQL in the native owner and owns the exact camelCase payload', () => {
    const sql = read('modules/pms/server/src/adapters/payment_status_postgres.rs');
    expect(sql).toContain('FROM pms_stripe_payments WHERE id=$1 AND company_id=$2');
    expect(sql).toContain('sqlx::query(PAYMENT_STATUS_SQL)');
    const http = read('modules/pms/server/src/adapters/payment_status_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/stripe-payments"');
    expect(http).toContain('get(payment_status)');
    expect(http).toContain('"data": view');
    const view = read('modules/pms/server/src/domain/payment_status.rs');
    expect(view).toContain('#[serde(rename_all = "camelCase")]');
    expect(view).toContain('payer_email_provided: bool');
    expect(read('platform/composition/src/private_development_api.rs')).toContain(
      'pms_payment_status_router',
    );
  });

  it('keeps the browser status read on the same bounded GET URL while POST stays on Next', () => {
    const browser = read('modules/pms/ui/src/components/promptpay-counter.tsx');
    expect(browser).toContain('/pms/stripe-payments?id=${encodeURIComponent(id)}');
    expect(browser).toContain('method: "POST"');
  });

  it('owns the POST create in the native PMS router with TS gate parity (r16w03)', () => {
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('post(create_stripe_payment_command)');
    expect(http).toContain('parse_create_stripe_payment_command');
    // Trait default stays fail-closed until the lead composition override
    // lands (r15w21 §g seam 1); the string remains after integration.
    expect(http).toContain('PMS_STRIPE_PAYMENT_UNAVAILABLE');
    const pg = read('modules/pms/server/src/adapters/stripe_payment_postgres.rs');
    expect(pg).toContain('fn capture_request_money');
    expect(pg).toContain(
      "promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'",
    );
    const domain = read('modules/pms/server/src/domain/stripe_payment.rs');
    expect(domain).toContain('require_property_ready');
    expect(domain).toContain('require_guest_open');
    const app = read('modules/pms/server/src/application/stripe_payment.rs');
    expect(app).toContain('create_gate_order_mirrors_retained_ts');
    expect(app).toContain('capture_request_money');
  });

  it('exposes owner composition seams for create, provider transport and Finance capture (r16w34)', () => {
    const pg = read('modules/pms/server/src/adapters/stripe_payment_postgres.rs');
    expect(pg).toContain('pub fn connection_mut(&mut self) -> &mut PgConnection');
    expect(pg).toContain('pub trait CounterRequestCapture');
    expect(pg).toContain('pub struct PgPmsCounterCapturingRepository');
    expect(pg).toContain('pub struct PgPmsCounterPurchaseGuard');
    expect(pg).toContain('pub struct UnavailableCounterRequestCapture');
    const provider = read('modules/pms/server/src/adapters/stripe_payment_provider.rs');
    expect(provider).toContain('pub struct TransportCounterPaymentProvider');
    expect(provider).toContain('pub trait CounterStripeTransport');
    expect(provider).toContain('pub fn refund_create_form');
    expect(provider).toContain('pub fn refund_facts');
    expect(provider).toContain('pub fn refund_idempotency_key');
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('impl From<PmsCreateStripePaymentCommand>');
    expect(http).toContain('post(create_stripe_payment_command)');
    const ownerPublic = read('modules/pms/server/src/public/stripe_payment.rs');
    expect(ownerPublic).toContain('PgPmsCounterCapturingRepository');
    expect(ownerPublic).toContain('TransportCounterPaymentProvider');
    expect(ownerPublic).toContain('CounterRequestCapture');
    expect(ownerPublic).toContain('PgPmsCounterPurchaseGuard');
  });

  it('routes only the bounded GET read through the proposed native path entry', () => {
    const environment = {
      ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/pms/stripe-payments',
    } as unknown as NodeJS.ProcessEnv;
    const base = '/api/v1/holdings/acme/pms/stripe-payments';
    expect(nativeApiPath(environment, `${base}?id=p-1`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(environment, base, 'acme.jesadakorn.com', 'POST')).toBe(false);
    expect(nativeApiPath(environment, `${base}?id=p-1`, 'unregistered.example.test', 'GET')).toBe(false);
  });
});
