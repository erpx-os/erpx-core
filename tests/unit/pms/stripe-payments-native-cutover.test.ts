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
  it('retires the shared handler: POST route gone, GET already native, both app stubs absent', () => {
    expect(exists(route), route).toBe(false);
    expect(read('modules/pms/ui/package.json')).not.toContain(
      '"./routes/api/v1/holdings/[holdingSlug]/pms/stripe-payments/route"');
    expect(read('scripts/architecture/workspace-app-routes.json')).not.toContain(
      'src/app/api/v1/holdings/[holdingSlug]/pms/stripe-payments/route.ts');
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

  it('keeps browser status read and create on the same bounded URL while POST is native-pinned (Next handler gone)', () => {
    // Waiver W-S01-2 (r50w09): POST pin routes to Leg A 503 until wired.
    const browser = read('modules/pms/ui/src/components/promptpay-counter.tsx');
    expect(browser).toContain('/pms/stripe-payments?id=${encodeURIComponent(id)}');
    expect(browser).toContain('method: "POST"');
  });

  it('routes bounded GET and POST through native path entries (POST pin live; backend waived W-S01-2 under B)', () => {
    const environment = {
      ERPX_DEV_NATIVE_PATHS:
        'acme.jesadakorn.com|GET|/api/v1/holdings/acme/pms/stripe-payments,' +
        'acme.jesadakorn.com|POST|/api/v1/holdings/acme/pms/stripe-payments',
    } as unknown as NodeJS.ProcessEnv;
    const base = '/api/v1/holdings/acme/pms/stripe-payments';
    expect(nativeApiPath(environment, `${base}?id=p-1`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    // POST=true proves pin parsing only; mounted Leg A answers 503
    // until wired (W-S01-2). Do not let green t6 read as backend readiness.
    expect(nativeApiPath(environment, base, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(environment, `${base}?id=p-1`, 'unregistered.example.test', 'GET')).toBe(false);
    expect(nativeApiPath(environment, base, 'unregistered.example.test', 'POST')).toBe(false);
  });
});
