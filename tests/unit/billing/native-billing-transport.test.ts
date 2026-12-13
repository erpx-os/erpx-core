import { access, readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { nativeBillingCommandRequest } from '../../../modules/billing/server/src/adapters/native-billing';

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
    expect(text).toContain('return { billing, command, invoice, holding };');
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
    expect(api).toContain('const data = await ports.command(');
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
    expect(api).toContain('const data = await ports.command(');
    const billing = await ts('application/billing.ts');
    const nativeActions = billing.match(/const nativeActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    expect(nativeActions).toContain('"enroll",');
    expect(billing).toContain('case "enroll": {');
    expect(api).toContain('"approve-target-extra",');
    expect(api).toContain('"rate-target",');
  });
});
