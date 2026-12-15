import { access, readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import {
  createNativeBillingClient,
  nativeBillingCommandRequest,
  nativeBillingConfiguration,
} from '../../../modules/billing/server/src/adapters/native-billing';
import { holdingTargetData } from '../../../modules/billing/server/src/domain/target';
import { billingInput } from '../../../modules/billing/server/src/domain/billing';

// Pass-3 census cut: the configuration/transport/command types, the evidence
// event type and the error class had zero production consumers (only these
// transport-injection tests pinned them), so they are internal now. The
// factories stay exported for the retained page; the Rust owner routers in
// billing_http.rs / invoice_http.rs / access_event_http.rs are the authority.
const ts = (path: string) =>
  readFile(new URL(`../../../modules/billing/server/src/${path}`, import.meta.url), 'utf8');
const adapter = () => ts('adapters/native-billing.ts');
const page = () => ts('public/native-billing-page.ts');

describe('native billing client surface', () => {
  it('does not export the configuration type', async () => {
    expect(await adapter()).not.toContain('export type NativeBillingConfiguration');
  });

  it('does not export the transport type', async () => {
    expect(await adapter()).not.toContain('export type NativeBillingTransport');
  });

  it('does not export the command input type', async () => {
    expect(await adapter()).not.toContain('export type NativeBillingCommandInput');
  });

  it('does not export the evidence access event type', async () => {
    expect(await adapter()).not.toContain('export type NativeEvidenceAccessEvent');
  });

  it('does not export the error class', async () => {
    expect(await adapter()).not.toContain('export class NativeBillingError');
  });

  it('keeps the error class internal for the failure policy', async () => {
    const text = await adapter();
    expect(text).toContain('class NativeBillingError extends Error');
    expect(text).toContain('error instanceof NativeBillingError');
  });

  it('exports the billing client factory for the retained page', async () => {
    expect(await adapter()).toContain('export function createNativeBillingClient(');
  });

  it('does not export the evidence access client factory', async () => {
    expect(await adapter()).not.toContain('export function createNativeEvidenceAccessClient(');
  });

  it('exports the availability probe', async () => {
    expect(await adapter()).toContain('export function nativeBillingAvailable(');
  });

  it('exports the configuration parser', async () => {
    expect(await adapter()).toContain('export function nativeBillingConfiguration(');
  });

  it('exports the failure policy', async () => {
    expect(await adapter()).toContain('export function nativeBillingFailure(');
  });

  it('exports the command request mapping', async () => {
    expect(await adapter()).toContain('export function nativeBillingCommandRequest(');
  });

  it('exports the page context and read input types', async () => {
    const text = await adapter();
    expect(text).toContain('export type NativeBillingPageContext');
    expect(text).toContain('export type NativeBillingReadInput');
  });

  it('returns no forecast method from the client factory', async () => {
    const text = await adapter();
    expect(text).toContain('return { billing, command, invoice, target, holding };');
    expect(text).not.toContain('const forecast = async');
  });

  it('retires the public native-billing barrel entirely', async () => {
    await expect(access(new URL('../../../modules/billing/server/src/public/native-billing.ts', import.meta.url))).rejects.toThrow();
    expect(await ts('domain/forecast.ts')).toContain('SeatForecastBaseline');
  });

  it('imports the adapter directly from the retained page', async () => {
    const text = await page();
    expect(text).toContain("from '../adapters/native-billing'");
    expect(text).not.toContain("from './native-billing'");
  });

  it('wires billing, command and invoice through the client', async () => {
    const text = await page();
    for (const call of ['instance.billing(', 'instance.command(', 'instance.invoice('])
      expect(text).toContain(call);
    expect(text).not.toContain('createNativeEvidenceAccessClient(');
    expect(text).toContain('nativeBillingCommandRequest(input)');
  });

  it('registers the billing workspace and cost routes in Rust', async () => {
    const rust = await ts('adapters/billing_http.rs');
    for (const route of [
      '/api/v1/holdings/{holding_slug}/billing',
      '/api/v1/holdings/{holding_slug}/billing/costs/record',
      '/api/v1/holdings/{holding_slug}/billing/costs/delete',
      '/api/v1/holdings/{holding_slug}/billing/costs/complete',
    ])
      expect(rust).toContain(route);
  });

  it('registers the invoice and evidence-access routes in Rust', async () => {
    expect(await ts('adapters/invoice_http.rs')).toContain(
      '/api/v1/holdings/{holding_slug}/billing/invoices',
    );
    expect(await ts('adapters/invoice_http.rs')).toContain(
      '/api/v1/holdings/{holding_slug}/billing/invoices/{invoice_id}/void',
    );
    expect(await ts('adapters/access_event_http.rs')).toContain(
      '/api/v1/holdings/{holding_slug}/billing/evidence/access',
    );
  });
});

// OCW914 / retire.billing.actions-round-5: `approve-target` is the next
// target family after `approve-target-extra` and `rate-target` (both already
// native-authoritative). Its Rust domain/application/adapter existed with no
// HTTP ingress and no TS transport mapping. This slice adds both, owner-local
// only. Dispatch flipped in the later composition mount slice
// (`billing_stripe.rs` real Stripe customer port behind the platform-admin
// gate); the retained TS case deletion remains a follow-up after live
// verification.
describe('billing approve-target native ingress (actions-round-5)', () => {
  it('registers the exact POST route in the Rust owner router', async () => {
    const http = await ts('adapters/target_approve_http.rs');
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/billing/target/approve",\n            post(approve_handler)',
    );
    expect(http).toContain('pub fn billing_approve_target_router(');
    expect(http).toContain('BillingApproveTargetHttpBackend');
    expect(http).toContain('struct ApproveBody');
    expect(http).toContain('#[serde(rename_all = "camelCase", deny_unknown_fields)]');
    expect(http).toContain('target_month: Option<String>');
    expect(http).toContain('Composition owns the session, authority and serializable Control unit.');
  });

  it('wires the router through the adapters and public modules', async () => {
    expect(await ts('adapters/mod.rs')).toContain('pub mod target_approve_http;');
    expect(await ts('public/mod.rs')).toContain('pub mod target_approve_http;');
    const pubHttp = await ts('public/target_approve_http.rs');
    expect(pubHttp).toContain('billing_approve_target_router');
    expect(pubHttp).toContain('BillingApproveTargetHttpBackend');
    expect(pubHttp).toContain('crate::adapters::target_approve_http');
  });

  it('keeps the retained domain validation codes at the HTTP boundary', async () => {
    const http = await ts('adapters/target_approve_http.rs');
    expect(http).toContain('"TARGET_MONTH_REQUIRED"');
    expect(http).toContain('StatusCode::CONFLICT');
    expect(http).toContain('"INVALID_BILLING_MONTH"');
    expect(http).toContain('The target billing source is invalid.');
    expect(http).toContain('command.validate()?');
    const domain = await ts('domain/approve_target.rs');
    expect(domain).toContain('pub const APPROVE_TARGET_ACTION: &str = "approve-target";');
    const app = await ts('application/approve_target.rs');
    // Platform-admin gate, unlike the Holding-owner target commands.
    expect(app).toContain('actor.require_cost_command(target, now)?;');
  });

  it('fails closed on configuration, source and backend errors with exact codes', async () => {
    const http = await ts('adapters/target_approve_http.rs');
    expect(http).toContain('BILLING_TARGET_APPROVE_HTTP_CONFIGURATION_INVALID');
    expect(http).toContain('BILLING_TARGET_APPROVE_SOURCE_INVALID');
    expect(http).toContain('"Use a valid target approval request."');
    expect(http).toContain('"COMMAND_KEY_REQUIRED"');
    expect(http).toContain('"ORIGIN_FORBIDDEN"');
    expect(http).toContain('response.data != json!({"ok": true})');
  });

  it('maps the TS command request byte-exactly to the native body and route', async () => {
    const client = await ts('adapters/native-billing.ts');
    expect(client).toContain(
      'case "approve-target":\n      return {\n        action: "approve-target",\n        body: { ...common, targetMonth: input.targetMonth },\n      };',
    );
    expect(client).toContain('input.action === "approve-target"\n                            ? "/target/approve"');
    expect(client).toContain('`approve-target` is the platform-admin exception');
    expect(client).toContain('`require_cost_command`');
  });

  it('flips live dispatch to native; TS case deletion stays a follow-up', async () => {
    const pubApprove = await ts('public/approve_target.rs');
    expect(pubApprove).toContain('UnavailableStripeCustomer');
    expect(pubApprove).toContain('fails closed when a mint is required');
    const api = await ts('application/api.ts');
    const apiSet = api.match(/const nativeBillingCommandActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    expect(apiSet).toContain('"approve-target",');
    expect(api).not.toContain('const data = await ports.command(');
    const billing = await ts('application/billing.ts');
    const nativeActions = billing.match(/const nativeActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    expect(nativeActions).toContain('"approve-target",');
    expect(billing).toContain('case "approve-target": {');
    expect(billing).toContain('adminActions');
    expect(api).toContain('"approve-target-extra",');
    expect(api).toContain('"rate-target",');
  });
});

// OCW990 / retire.billing.actions-round-6: `enroll` is the next native
// action family after `approve-target` (round-5). Unlike approve-target,
// no Rust domain/application existed, so this slice adds the full
// owner-local stack: domain facts + legacy-subscription judgement,
// application command (advance loop copied from approve-target), a
// PostgreSQL adapter mirroring the existing owner-write kinds, HTTP
// ingress, and the TS transport mapping. Dispatch flipped in the later
// composition mount slice (`billing_stripe.rs` real ports behind the
// Holding-owner gate); the retained TS case deletion remains a follow-up
// after live verification.
describe('billing enroll native ingress (actions-round-6)', () => {
  it('registers the exact POST route in the Rust owner router', async () => {
    const http = await ts('adapters/enroll_http.rs');
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/billing/hosted/enroll",\n            post(enroll_handler)',
    );
    expect(http).toContain('pub fn billing_enroll_router(');
    expect(http).toContain('BillingEnrollHttpBackend');
    expect(http).toContain('struct EnrollBody');
    expect(http).toContain('#[serde(rename_all = "camelCase", deny_unknown_fields)]');
    expect(http).toContain('plan_id: Option<String>');
    expect(http).toContain('Composition supplies the session, authority, serializable Control unit');
  });

  it('wires the router and command through the adapters and public modules', async () => {
    expect(await ts('adapters/mod.rs')).toContain('pub mod enroll_http;');
    expect(await ts('adapters/mod.rs')).toContain('pub mod enroll_postgres;');
    expect(await ts('public/mod.rs')).toContain('pub mod enroll;');
    expect(await ts('public/mod.rs')).toContain('pub mod enroll_http;');
    const pubHttp = await ts('public/enroll_http.rs');
    expect(pubHttp).toContain('billing_enroll_router');
    expect(pubHttp).toContain('BillingEnrollHttpBackend');
    expect(pubHttp).toContain('crate::adapters::enroll_http');
    const pubEnroll = await ts('public/enroll.rs');
    expect(pubEnroll).toContain('PgBillingEnrollCommand');
    expect(pubEnroll).toContain('UnavailableStripeLegacySubscriptions');
    expect(pubEnroll).toContain('execute_enroll_with_stripe_ports');
  });

  it('keeps the retained gate and failure codes in the Rust layers', async () => {
    const domain = await ts('domain/enroll.rs');
    expect(domain).toContain('pub const ENROLL_ACTION: &str = "enroll";');
    expect(domain).toContain('"ALREADY_ENROLLED", "A Hosted enrollment already exists."');
    expect(domain).toContain('"PLAN_REQUIRED", "Choose a Support plan."');
    expect(domain).toContain('"LEGACY_REVIEW_REQUIRED"');
    expect(domain).toContain('"LEGACY_ACTIVE"');
    expect(domain).toContain('STRIPE_SUBSCRIPTIONS_PORT_UNAVAILABLE');
    const app = await ts('application/enroll.rs');
    // Holding-owner gate, the same actor set as the retained non-admin
    // command and its native enrollment siblings; never platform-admin.
    expect(app).toContain('actor.require_target_command(target, now)?;');
    expect(app).not.toContain('actor.require_cost_command(target, now)?;');
    expect(app).toContain('UnavailableStripeLegacySubscriptions');
    expect(app).toContain('fn ensure_account');
    const http = await ts('adapters/enroll_http.rs');
    expect(http).toContain('BILLING_ENROLL_HTTP_CONFIGURATION_INVALID');
    expect(http).toContain('BILLING_ENROLL_SOURCE_INVALID');
    expect(http).toContain('"Use a valid enrollment request."');
    expect(http).toContain('"COMMAND_KEY_REQUIRED"');
    expect(http).toContain('"ORIGIN_FORBIDDEN"');
    expect(http).toContain('response.data != json!({"ok": true})');
    expect(http).toContain('command.validate()?');
  });

  it('maps the TS command request byte-exactly to the native body and route', async () => {
    const client = await ts('adapters/native-billing.ts');
    expect(client).toContain(
      'case "enroll":\n      return {\n        action: "enroll",\n        body: { ...common, planId: input.planId },\n      };',
    );
    expect(client).toContain('input.action === "enroll"\n                              ? "/hosted/enroll"');
    expect(client).toContain('`enroll` is the Holding-owner counterpart');
    expect(client).toContain('`require_target_command`');
    expect(
      nativeBillingCommandRequest({
        action: 'enroll',
        version: 0,
        reason: 'Start hosted support',
        planId: 'standard',
      }),
    ).toEqual({
      action: 'enroll',
      body: { version: 0, reason: 'Start hosted support', planId: 'standard' },
    });
    // An absent planId is dropped by JSON serialization, leaving the
    // native domain to answer PLAN_REQUIRED exactly as retained.
    const absent = nativeBillingCommandRequest({
      action: 'enroll',
      version: 0,
      reason: 'Start hosted support',
    });
    expect(JSON.parse(JSON.stringify(absent?.body))).toEqual({
      version: 0,
      reason: 'Start hosted support',
    });
  });

  it('flips live dispatch to native; TS case deletion stays a follow-up', async () => {
    const pubEnroll = await ts('public/enroll.rs');
    expect(pubEnroll).toContain('UnavailableStripeCustomer');
    expect(pubEnroll).toContain('fail closed when their step is required');
    const api = await ts('application/api.ts');
    const apiSet = api.match(/const nativeBillingCommandActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    expect(apiSet).toContain('"enroll",');
    expect(api).not.toContain('const data = await ports.command(');
    const billing = await ts('application/billing.ts');
    const nativeActions = billing.match(/const nativeActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    expect(nativeActions).toContain('"enroll",');
    expect(billing).toContain('case "enroll": {');
    expect(api).toContain('"approve-target-extra",');
    expect(api).toContain('"rate-target",');
  });
});

// Holdings billing catch-all census: the enrollment (`change-plan`,
// `cancel-hosted`, `withdraw`) and admin (`revise-plan`, `assign-target`)
// Rust routers already existed and composition already mounted both per
// Holding, but the TS transport returned `undefined` for these actions, so
// the retained handler fell through to the TS service, which fails them
// closed with NATIVE_BILLING_REQUIRED. This slice wires the TS command
// request mapping, route dispatch and api.ts native set to the mounted
// Rust routers. The Stripe payment actions (`portal`, `setup`,
// `resolve-legacy`, `payment-mode`) stay retained: their Rust router has
// no composition mount yet.
describe('billing enrollment and admin native dispatch (holdings-billing census)', () => {
  it('registers the exact POST routes in the Rust owner routers', async () => {
    const enrollment = await ts('adapters/enrollment_command_http.rs');
    for (const route of [
      '/api/v1/holdings/{holding_slug}/billing/plans/change',
      '/api/v1/holdings/{holding_slug}/billing/hosted/cancel',
      '/api/v1/holdings/{holding_slug}/billing/hosted/withdraw',
    ])
      expect(enrollment).toContain(route);
    expect(enrollment).toContain('pub fn billing_enrollment_command_router(');
    expect(enrollment).toContain('struct ChangePlanBody');
    expect(enrollment).toContain('struct EnrollmentBody');
    const admin = await ts('adapters/admin_command_http.rs');
    for (const route of [
      '/api/v1/holdings/{holding_slug}/billing/plans/revise',
      '/api/v1/holdings/{holding_slug}/billing/target/assign',
    ])
      expect(admin).toContain(route);
    expect(admin).toContain('pub fn billing_admin_command_router(');
    expect(admin).toContain('struct RevisePlanBody');
    expect(admin).toContain('struct AssignTargetBody');
  });

  it('keeps the retained gates in the Rust application layer', async () => {
    expect(await ts('application/enrollment_command.rs')).toContain(
      'actor.require_target_command(target, now)?;',
    );
    const adminApp = await ts('application/admin_command.rs');
    expect(adminApp).toContain('actor.require_cost_command(target, now)?;');
    expect(adminApp.match(/actor\.require_cost_command\(target, now\)\?;/g)).toHaveLength(2);
  });

  it('maps each TS command request byte-exactly to the native body', async () => {
    expect(
      nativeBillingCommandRequest({
        action: 'change-plan',
        version: 2,
        reason: 'Switch to priority support',
        planId: 'priority',
      }),
    ).toEqual({
      action: 'change-plan',
      body: { version: 2, reason: 'Switch to priority support', planId: 'priority' },
    });
    // An absent planId is dropped by JSON serialization, leaving the
    // native domain to answer PLAN_REQUIRED exactly as retained.
    const absentPlan = nativeBillingCommandRequest({
      action: 'change-plan',
      version: 2,
      reason: 'Switch to priority support',
    });
    expect(JSON.parse(JSON.stringify(absentPlan?.body))).toEqual({
      version: 2,
      reason: 'Switch to priority support',
    });
    for (const action of ['cancel-hosted', 'withdraw'] as const) {
      expect(
        nativeBillingCommandRequest({ action, version: 1, reason: 'Scheduled change only' }),
      ).toEqual({ action, body: { version: 1, reason: 'Scheduled change only' } });
    }
    expect(
      nativeBillingCommandRequest({
        action: 'revise-plan',
        version: 3,
        reason: 'Raise standard support price',
        planId: 'standard',
        supportSatang: 15000,
        planRevision: 2,
      }),
    ).toEqual({
      action: 'revise-plan',
      body: {
        version: 3,
        reason: 'Raise standard support price',
        planId: 'standard',
        supportSatang: 15000,
        planRevision: 2,
      },
    });
    const absentRevision = nativeBillingCommandRequest({
      action: 'revise-plan',
      version: 3,
      reason: 'Raise standard support price',
      planId: 'standard',
    });
    expect(JSON.parse(JSON.stringify(absentRevision?.body))).toEqual({
      version: 3,
      reason: 'Raise standard support price',
      planId: 'standard',
    });
    expect(
      nativeBillingCommandRequest({
        action: 'assign-target',
        version: 4,
        reason: 'Assign sandbox target price',
        targetMonth: '2027-01',
        targetMode: 'sandbox_invoice',
        priceId: 'price-1',
      }),
    ).toEqual({
      action: 'assign-target',
      body: {
        version: 4,
        reason: 'Assign sandbox target price',
        targetMonth: '2027-01',
        targetMode: 'sandbox_invoice',
        priceId: 'price-1',
      },
    });
    // The Stripe payment actions dispatch to the native payment router:
    // link bodies are exactly {version, reason}; payment-mode also
    // carries paymentMode/consent when present.
    for (const action of ['portal', 'setup', 'resolve-legacy'] as const) {
      expect(
        nativeBillingCommandRequest({
          action,
          version: 1,
          reason: 'Retained Stripe payment action',
          paymentMode: 'manual',
        }),
      ).toEqual({
        action,
        body: { version: 1, reason: 'Retained Stripe payment action' },
      });
    }
    expect(
      nativeBillingCommandRequest({
        action: 'payment-mode',
        version: 1,
        reason: 'Retained Stripe payment action',
        paymentMode: 'manual',
      }),
    ).toEqual({
      action: 'payment-mode',
      body: {
        version: 1,
        reason: 'Retained Stripe payment action',
        paymentMode: 'manual',
      },
    });
  });

  it('routes each action to its mounted Rust sub-path', async () => {
    const client = await adapter();
    for (const [action, route] of [
      ['change-plan', '/plans/change'],
      ['cancel-hosted', '/hosted/cancel'],
      ['withdraw', '/hosted/withdraw'],
      ['revise-plan', '/plans/revise'],
      ['assign-target', '/target/assign'],
    ] as const) {
      expect(client).toContain(`input.action === "${action}"`);
      expect(client).toContain(`"${route}"`);
    }
    expect(client).toContain('case "change-plan":');
    expect(client).toContain('case "cancel-hosted":');
    expect(client).toContain('case "withdraw":');
    expect(client).toContain('case "revise-plan":');
    expect(client).toContain('case "assign-target":');
  });

  it('flips live dispatch to native while the retained service stays fail-closed', async () => {
    const api = await ts('application/api.ts');
    const apiSet = api.match(/const nativeBillingCommandActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    for (const action of ['change-plan', 'cancel-hosted', 'withdraw', 'revise-plan', 'assign-target', 'portal', 'setup', 'resolve-legacy', 'payment-mode'])
      expect(apiSet).toContain(`"${action}",`);
    // No retained TS command fallthrough remains in the handler.
    expect(api).not.toContain('const data = await ports.command(');
    const billing = await ts('application/billing.ts');
    const nativeActions = billing.match(/const nativeActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    for (const action of ['change-plan', 'cancel-hosted', 'withdraw', 'revise-plan', 'assign-target', 'portal', 'setup', 'resolve-legacy', 'payment-mode'])
      expect(nativeActions).toContain(`"${action}",`);
    expect(billing).not.toContain('case "portal":');
    expect(billing).not.toContain('case "payment-mode":');
  });
});

// Wave-2 shape slice: the Rust Holding-owner target read returns the
// deliberately narrowed projection (`holding_target_data` in
// holding_target_http.rs). The TS owner now serves that identical shape on
// the Holding surface: a validated native client read when configured, and
// the retained read projected by the TS mirror of `holding_target_data`
// otherwise. The Platform surface keeps the full view.
const wave2Price = {
  id: 'price-1',
  effectiveMonth: '2026-11',
  baseMonthlySatang: 9900,
  includedOriginalBytes: 1073741824,
  storageSatangPerGbMonth: 250,
  aiMarkupPercent: 20,
  seatTermsStatus: 'defined' as const,
  includedSeats: 3,
  seatMonthlySatang: 4900,
  storageAllowanceMode: 'per_paid_seat_time' as const,
  ratingEnabled: true,
};
const wave2Line = (
  kind: 'base' | 'storage' | 'ai' | 'extra' | 'seat',
  sourceKey: string | null,
  reconciliationStatus: 'verified' | 'missing' | 'not_required',
) => ({
  kind,
  description: `${kind} line`,
  amountSatang: 100,
  sourceKey,
  measuredQuantity: '1',
  verifiedProviderCostSatang: null,
  evidenceId: null,
  statementId: null,
  reconciliationStatus,
  provider: null,
  fundingSource: null,
  requestStatus: null,
  providerUnits: null,
});
const wave2FullView = {
  holdingId: 'h001',
  month: '2026-11',
  assignment: {
    effectiveMonth: '2026-11',
    mode: 'shadow' as const,
    priceId: 'price-1',
    serviceStartedAt: 1761955200000,
  },
  price: wave2Price,
  measuredEvidence: {
    snapshot: {
      id: 'snapshot-1',
      refreshedAt: 1764326400000,
      sourceCount: 7,
      seatSourceCount: 2,
      aiCoverage: 'measured' as const,
      storageCoverage: 'partial' as const,
      seatCoverage: 'measured' as const,
    },
    ai: {
      requests: 11,
      inputTokens: 1000,
      outputTokens: 500,
      platformSucceeded: 3,
      platformVerified: 2,
      platformPending: 1,
      byok: 4,
      failed: 5,
      simulation: 6,
      unknown: 7,
      verifiedProviderCostSatang: 800,
      chargeableVerifiedProviderCostSatang: 700,
      totalProviderCostSatang: 900,
      sources: [
        {
          sourceKey: 'a'.repeat(64),
          companyId: 'c001',
          branchId: null,
          provider: 'provider-x',
          fundingSource: 'erpx' as const,
          requestStatus: null,
          gatewayStatus: null,
          providerUnits: null,
          costStatus: null,
          verifiedProviderCostSatang: 800,
          costEvidenceKey: null,
          billableStatus: 'verified_cost' as const,
        },
      ],
    },
    storage: {
      originalCount: 4,
      activeBytesAtEnd: 2048,
      byteMilliseconds: '123',
      coverage: 'measured' as const,
    },
    seats: {
      distinctUsers: 2,
      activeSeatMilliseconds: '456',
      coverage: 'measured' as const,
      activeNow: { status: 'measured' as const, count: 2, asOf: 1764326400000 },
    },
    operatingCosts: {
      categories: {
        infrastructure: { status: 'verified' as const, amountSatang: 100 },
        backup: { status: 'unavailable' as const, amountSatang: null },
        stripe: { status: 'verified' as const, amountSatang: 30 },
        support: { status: 'verified' as const, amountSatang: 0 },
      },
      totalVerifiedSatang: 130,
    },
  },
  completeness: {
    ready: false,
    missing: [
      'ai_unverified:provider-x',
      'ai_unverified:provider-y',
      'snapshot_missing',
      'snapshot_missing:extra',
    ],
    meterSnapshotId: 'snapshot-1',
  },
  approval: { eligible: false, blockers: ['ai_unverified'] },
  lines: [
    wave2Line('base', null, 'not_required'),
    wave2Line('seat', 'seat-source', 'not_required'),
    wave2Line('seat', null, 'not_required'),
    wave2Line('ai', 'ai-source', 'verified'),
  ],
  sources: [
    wave2Line('ai', 's1', 'verified'),
    wave2Line('ai', 's2', 'missing'),
    wave2Line('ai', 's3', 'not_required'),
    wave2Line('storage', 's4', 'verified'),
  ],
  statementReconciliation: [],
  totalSatang: 12345,
  invoice: { id: 'inv-1', totalSatang: 12345, status: 'draft', stripeId: null },
  state: 'held' as const,
};
// Byte-for-key the data object in the Rust SUCCESS_BODY pin
// (holding_target_http.rs tests): the same fixture must project identically.
const wave2NarrowedView = {
  holdingId: 'h001',
  month: '2026-11',
  assignment: {
    effectiveMonth: '2026-11',
    mode: 'shadow',
    priceId: 'price-1',
    serviceStartedAt: 1761955200000,
  },
  price: wave2Price,
  measuredEvidence: {
    snapshot: {
      refreshedAt: 1764326400000,
      sourceCount: 7,
      seatSourceCount: 2,
      aiCoverage: 'measured',
      storageCoverage: 'partial',
      seatCoverage: 'measured',
    },
    ai: {
      requests: 11,
      inputTokens: 1000,
      outputTokens: 500,
      platformSucceeded: 3,
      platformVerified: 2,
      platformPending: 1,
      byok: 4,
      failed: 5,
      simulation: 6,
      unknown: 7,
    },
    storage: {
      originalCount: 4,
      activeBytesAtEnd: 2048,
      byteMilliseconds: '123',
      coverage: 'measured',
    },
    seats: {
      distinctUsers: 2,
      activeSeatMilliseconds: '456',
      coverage: 'measured',
      activeNow: { status: 'measured', count: 2, asOf: 1764326400000 },
    },
  },
  completeness: {
    ready: false,
    missing: ['ai_unverified', 'snapshot_missing'],
    meterSnapshotId: 'snapshot-1',
  },
  measuredSourceCount: 7,
  verification: { required: 2, verified: 1 },
  lines: [
    { kind: 'base', description: 'base line', amountSatang: 100, measuredQuantity: '1' },
    { kind: 'seat', description: 'seat line', amountSatang: 100, measuredQuantity: '1' },
    { kind: 'ai', description: 'ai line', amountSatang: 100, measuredQuantity: '1' },
  ],
  totalSatang: 12345,
  invoice: { id: 'inv-1', totalSatang: 12345, status: 'draft', stripeId: null },
  state: 'held',
};

describe('billing holding target narrowed projection (wave-2 shape slice)', () => {
  it('pins the Rust route and projection keys', async () => {
    const http = await ts('adapters/holding_target_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/billing/target"');
    expect(http).toContain('pub fn holding_target_data(');
    expect(http).toContain('"measuredSourceCount"');
    expect(http).toContain('"verification": {"required": required, "verified": verified}');
    expect(http).toContain('line.kind != "seat" || line.source_key.is_none()');
  });

  it('projects the full view byte-for-key to the Rust narrowed shape', () => {
    expect(holdingTargetData(wave2FullView as never)).toEqual(wave2NarrowedView);
  });

  it('emits null snapshot and measuredSourceCount without a snapshot', () => {
    const view = {
      ...wave2FullView,
      measuredEvidence: { ...wave2FullView.measuredEvidence, snapshot: null },
    };
    const projected = holdingTargetData(view as never);
    expect(projected.measuredEvidence.snapshot).toBeNull();
    expect(projected.measuredSourceCount).toBeNull();
    expect(Object.keys(projected)).toHaveLength(12);
    expect(projected).not.toHaveProperty('approval');
    expect(projected).not.toHaveProperty('sources');
    expect(projected).not.toHaveProperty('statementReconciliation');
    expect(projected.measuredEvidence).not.toHaveProperty('operatingCosts');
  });

  it('validates the native narrowed read and routes GET target?month', async () => {
    const seen: { method: string; url: string }[] = [];
    const client = createNativeBillingClient(
      nativeBillingConfiguration(
        JSON.stringify({
          privateBaseUrl: 'http://127.0.0.1:4310',
          timeoutMs: 5000,
          holdings: [
            { origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' },
          ],
        }),
      ),
      (async (method: string, url: URL) => {
        seen.push({ method, url: String(url) });
        return new Response(
          JSON.stringify({
            data: wave2NarrowedView,
            context: {
              userId: 'owner-1',
              holdingId: 'h001',
              platform: false,
              role: 'holding_owner',
              assignmentId: 'assignment-1',
              expiresAt: Date.now() + 60000,
            },
          }),
          { status: 200, headers: { 'content-type': 'application/json' } },
        );
      }) as never,
    );
    const incoming = new Headers({ host: 'acme.example.test' });
    const actor = {
      userId: 'owner-1',
      holdingId: 'h001',
      holdingSlug: 'acme',
      platform: false,
      role: 'holding_owner',
      assignmentId: 'assignment-1',
    };
    const input = { holdingId: 'h001', holdingSlug: 'acme', month: '2026-11' };
    await expect(client.target(incoming, actor, input)).resolves.toEqual(wave2NarrowedView);
    expect(seen).toEqual([
      {
        method: 'GET',
        url: 'http://127.0.0.1:4310/api/v1/holdings/acme/billing/target?month=2026-11',
      },
    ]);
  });

  it('fails closed on full-view leakage, holding drift and context drift', async () => {
    const make = (data: unknown, contextUserId = 'owner-1') =>
      createNativeBillingClient(
        nativeBillingConfiguration(
          JSON.stringify({
            privateBaseUrl: 'http://127.0.0.1:4310',
            timeoutMs: 5000,
            holdings: [
              { origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' },
            ],
          }),
        ),
        (async () =>
          new Response(
            JSON.stringify({
              data,
              context: {
                userId: contextUserId,
                holdingId: 'h001',
                platform: false,
                role: 'holding_owner',
                assignmentId: 'assignment-1',
                expiresAt: Date.now() + 60000,
              },
            }),
            { status: 200, headers: { 'content-type': 'application/json' } },
          )) as never,
      );
    const incoming = new Headers({ host: 'acme.example.test' });
    const actor = {
      userId: 'owner-1',
      holdingId: 'h001',
      holdingSlug: 'acme',
      platform: false,
      role: 'holding_owner',
      assignmentId: 'assignment-1',
    };
    const input = { holdingId: 'h001', holdingSlug: 'acme', month: '2026-11' };
    const leaked = { ...wave2NarrowedView, approval: { eligible: false, blockers: [] } };
    await expect(make(leaked).target(incoming, actor, input)).rejects.toMatchObject({
      code: 'NATIVE_BILLING_RESPONSE_INVALID',
    });
    const drifted = { ...wave2NarrowedView, holdingId: 'h002' };
    await expect(make(drifted).target(incoming, actor, input)).rejects.toMatchObject({
      code: 'NATIVE_BILLING_CONTEXT_CHANGED',
    });
    await expect(
      make(wave2NarrowedView, 'other-owner').target(incoming, actor, input),
    ).rejects.toMatchObject({ code: 'NATIVE_BILLING_CONTEXT_CHANGED' });
    const wrongMonth = { ...wave2NarrowedView, month: '2026-12' };
    await expect(make(wrongMonth).target(incoming, actor, input)).rejects.toMatchObject({
      code: 'NATIVE_BILLING_RESPONSE_INVALID',
    });
  });

  it('serves the narrowed shape on the Holding surface and the full view on Platform', async () => {
    const { createBillingApi } = await import('@erpx/billing-server/application/api');
    const ports = {
      ready: async () => {},
      repository: {
        holdingSlug: async () => ({ rows: [{ slug: 'acme' }] }),
      },
      platformActor: async () => ({
        userId: 'admin',
        email: 'admin@test',
        role: 'platform_admin',
        assignmentId: 'assignment-1',
      }),
      workActor: async () => ({
        userId: 'owner-1',
        email: 'owner@test',
        role: 'holding_owner',
        holdingId: 'h001',
        assignmentId: 'assignment-1',
      }),
      companyAuthority: async () => {},
      error: (status: number, code: string, message: string) =>
        Object.assign(new Error(message), { status, code }),
      errorResponse: (error: { status?: number; code?: string }) =>
        Response.json({ code: error.code }, { status: error.status ?? 500 }),
      now: () => 1764326400000,
      id: () => 'id',
      origin: () => 'https://fixture.example',
      publicOrigin: () => 'https://fixture.example',
      target: async () => wave2FullView,
      view: async () => undefined,
      body: async () => ({}),
      command: async () => ({ ok: true }),
    };
    const ctx = (path: string[]) => ({
      params: Promise.resolve({ holdingSlug: 'acme', path }),
    });
    // Holding + configured native read: narrowed passthrough, no TS read.
    const nativePorts = {
      ...ports,
      target: async () => {
        throw new Error('retained target read must not run');
      },
      nativeTarget: async () => wave2NarrowedView,
    };
    const holdingRun = createBillingApi(nativePorts as never).billingHandler(false);
    const nativeResponse = await holdingRun(
      new Request('https://acme.example.test/api/v1/holdings/acme/billing/target?month=2026-11'),
      ctx(['target']),
    );
    expect(nativeResponse.status).toBe(200);
    expect((await nativeResponse.json()).data).toEqual(wave2NarrowedView);
    // Holding + unconfigured native: retained read projected to same shape.
    const fallbackPorts = {
      ...ports,
      nativeTarget: async () => undefined,
    };
    const fallbackRun = createBillingApi(fallbackPorts as never).billingHandler(false);
    const fallbackResponse = await fallbackRun(
      new Request('https://acme.example.test/api/v1/holdings/acme/billing/target?month=2026-11'),
      ctx(['target']),
    );
    expect(fallbackResponse.status).toBe(200);
    expect((await fallbackResponse.json()).data).toEqual(wave2NarrowedView);
    // Platform: direct-to-TS target fails closed (404); the pinned
    // gateway path is served by the native platform target router.
    let nativeConsulted = false;
    const platformPorts = {
      ...ports,
      nativeTarget: async () => {
        nativeConsulted = true;
        return wave2NarrowedView;
      },
    };
    const platformRun = createBillingApi(platformPorts as never).billingHandler(true);
    const platformResponse = await platformRun(
      new Request('https://fixture.example/api?holdingId=h001&month=2026-11'),
      ctx(['target']),
    );
    expect(platformResponse.status).toBe(404);
    expect(nativeConsulted).toBe(false);
  });
});

// Wave-2 POST census: every one of the 24 billing actions is now accounted
// for. 18 dispatch through the native command transport (wave-1 pattern),
// `approve`/`void` dispatch through the native invoice command, and the
// Stripe four stay on the retained TS command because their Rust router
// exists owner-side with no composition mount (lead-owned). There is no
// remaining mounted-but-undispatched group to cut over.
describe('billing POST action census (wave-2)', () => {
  const stripeFour = ['portal', 'setup', 'resolve-legacy', 'payment-mode'] as const;
  const commandActions = [
    'cost',
    'delete-cost',
    'complete-costs',
    'retry',
    'approve-target-rollout',
    'verify-statement',
    'verify-provider-cost',
    'record-operating-cost',
    'review-target-capacity',
    'approve-target-extra',
    'rate-target',
    'enroll',
    'approve-target',
    'change-plan',
    'cancel-hosted',
    'withdraw',
    'revise-plan',
    'assign-target',
  ] as const;

  it('enumerates exactly the 24 actions and maps every command action', () => {
    const options = (
      billingInput.shape.action as unknown as { options: readonly string[] }
    ).options;
    expect(options).toHaveLength(24);
    expect([...options].sort()).toEqual(
      [...commandActions, 'approve', 'void', ...stripeFour].sort(),
    );
    for (const action of options) {
      const mapped = nativeBillingCommandRequest({
        action: action as never,
        version: 1,
        reason: 'Wave two census reason',
      });
      if ((stripeFour as readonly string[]).includes(action)) {
        expect(mapped?.action).toBe(action);
      } else if (action !== 'approve' && action !== 'void') {
        expect(mapped?.action).toBe(action);
      }
    }
  });

  it('keeps dispatch sets exact: 22 command + invoice pair', async () => {
    const api = await ts('application/api.ts');
    const apiSet = api.match(/const nativeBillingCommandActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    for (const action of commandActions) expect(apiSet).toContain(`"${action}",`);
    for (const action of stripeFour) expect(apiSet).toContain(`"${action}",`);
    for (const action of ['approve', 'void'])
      expect(apiSet).not.toContain(`"${action}",`);
    expect(api).toContain('input.action === "approve"');
    expect(api).toContain('ports.nativeInvoiceCommand');
    const billing = await ts('application/billing.ts');
    const nativeActions = billing.match(/const nativeActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    for (const action of [...commandActions, 'approve', 'void'])
      expect(nativeActions).toContain(`"${action}",`);
    for (const action of stripeFour) expect(nativeActions).toContain(`"${action}",`);
  });

  it('pins every mounted Rust router in composition and the Stripe payment mount', async () => {
    const composition = await readFile(
      new URL(
        '../../../platform/composition/src/private_development_api.rs',
        import.meta.url,
      ),
      'utf8',
    );
    for (const mount of [
      'billing_http::billing_router(',
      'holding_target_http::billing_holding_target_router(',
      'admin_command_http::billing_admin_command_router(',
      'enrollment_command_http::billing_enrollment_command_router(',
      'enroll_http::billing_enroll_router(',
      'target_approve_http::billing_approve_target_router(',
      'invoice_http::billing_invoice_router(',
      'target_rollout_http::billing_target_rollout_router(',
      'target_provider_http::billing_target_provider_router(',
      'retry_job_http::billing_retry_job_router(',
      'target_evidence_http::billing_target_evidence_router(',
      'target_rate_http::billing_rate_target_router(',
    ])
      expect(composition).toContain(mount);
    // The Stripe payment router is composition-mounted behind real ports.
    expect(composition).toContain(
      'payment_command_http::billing_payment_command_router(',
    );
    expect(composition).toContain('BillingPaymentBackend');
    const billingStripe = await readFile(
      new URL(
        '../../../platform/composition/src/billing_stripe.rs',
        import.meta.url,
      ),
      'utf8',
    );
    expect(billingStripe).toContain('CompositionStripePayment');
    expect(await ts('adapters/payment_command_http.rs')).toContain(
      'pub fn billing_payment_command_router(',
    );
  });
});
