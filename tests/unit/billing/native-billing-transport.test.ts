import { access, readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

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
// only: dispatch is NOT flipped yet, because composition must still mount the
// router behind the platform-admin gate with a real Stripe customer port
// (platform/composition/** is outside this task's allowlist), and the retained
// TS case still has live callers (the API fallback command port and the
// billing-target integration oracle outside this task's allowlist).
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

  it('does not flip live dispatch or delete the TS case in this slice', async () => {
    const pubApprove = await ts('public/approve_target.rs');
    expect(pubApprove).toContain('UnavailableStripeCustomer');
    expect(pubApprove).toContain('fails closed when a mint is required');
    const api = await ts('application/api.ts');
    const apiSet = api.match(/const nativeBillingCommandActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    expect(apiSet).not.toContain('"approve-target",');
    expect(api).toContain('const data = await ports.command(');
    const billing = await ts('application/billing.ts');
    const nativeActions = billing.match(/const nativeActions = new Set[\s\S]*?\]\);/)?.[0] ?? '';
    expect(nativeActions).not.toContain('"approve-target",');
    expect(billing).toContain('case "approve-target": {');
    expect(billing).toContain('adminActions');
    expect(api).toContain('"approve-target-extra",');
    expect(api).toContain('"rate-target",');
  });
});
