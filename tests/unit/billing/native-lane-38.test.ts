import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

// Pass-3 census cut: the lane-38 factory and transport type were test-only
// exports (production reaches the client through the env-bound wrappers), so
// they are internal now. The Rust owner router in native_lane_38/http.rs is
// the authority; these pins hold the TS absence and the Rust routes.
const ts = (path: string) =>
  readFile(new URL(`../../../modules/billing/server/src/${path}`, import.meta.url), 'utf8');
const client = () => ts('adapters/native-lane-38/client.ts');
const rustHttp = () => ts('adapters/native_lane_38/http.rs');

const ROUTES = [
  '/api/v1/holdings/{holding_slug}/billing/native-lane-38/watermarks',
  '/api/v1/holdings/{holding_slug}/billing/native-lane-38/evidence/commercial-subscriptions',
  '/api/v1/holdings/{holding_slug}/billing/native-lane-38/evidence/commercial-subscription',
  '/api/v1/holdings/{holding_slug}/billing/native-lane-38/evidence/overdue-invoices',
  '/api/v1/holdings/{holding_slug}/billing/native-lane-38/evidence/overdue-invoice',
];

describe('native lane 38 billing client surface', () => {
  it('does not export the factory', async () => {
    expect(await client()).not.toContain('export function createNativeLane38Client');
  });

  it('does not export the transport type', async () => {
    expect(await client()).not.toContain('export type NativeLane38Transport');
  });

  it('keeps the factory internal for the env-bound wrappers', async () => {
    expect(await client()).toContain('function createNativeLane38Client(');
  });

  it('keeps the transport type internal', async () => {
    expect(await client()).toContain('type NativeLane38Transport = (');
  });

  it('exports the watermarks wrapper for the executive adapter', async () => {
    expect(await client()).toContain('export async function nativeBillingWatermarks(');
  });

  it('exports the commercial-subscriptions wrapper', async () => {
    expect(await client()).toContain('export async function nativeBillingCommercialSubscriptions(');
  });

  it('exports the commercial-subscription wrapper', async () => {
    expect(await client()).toContain('export async function nativeBillingCommercialSubscription(');
  });

  it('exports the overdue-invoices wrapper', async () => {
    expect(await client()).toContain('export async function nativeBillingOverdueInvoices(');
  });

  it('exports the overdue-invoice wrapper', async () => {
    expect(await client()).toContain('export async function nativeBillingOverdueInvoice(');
  });

  it('calls the watermarks route from TypeScript', async () => {
    expect(await client()).toContain('/billing/native-lane-38/watermarks');
  });

  it('calls the evidence routes from TypeScript', async () => {
    expect(await client()).toContain('/billing/native-lane-38/evidence/');
  });

  it('registers the watermarks route in the Rust owner router', async () => {
    expect(await rustHttp()).toContain(ROUTES[0]);
  });

  it('registers the commercial-subscriptions route in Rust', async () => {
    expect(await rustHttp()).toContain(ROUTES[1]);
  });

  it('registers the commercial-subscription route in Rust', async () => {
    expect(await rustHttp()).toContain(ROUTES[2]);
  });

  it('registers the overdue-invoices route in Rust', async () => {
    expect(await rustHttp()).toContain(ROUTES[3]);
  });

  it('registers the overdue-invoice route in Rust', async () => {
    expect(await rustHttp()).toContain(ROUTES[4]);
  });

  it('keeps the executive watermarks adapter on the wrapper', async () => {
    const watermarks = await ts('adapters/executive-metric-watermarks.ts');
    expect(watermarks).toContain("from './native-lane-38/client'");
    expect(watermarks).toContain('nativeBillingWatermarks(context)');
  });

  it('keeps the executive evidence adapter on the wrappers', async () => {
    const evidence = await ts('adapters/executive-main-evidence-sources.ts');
    expect(evidence).toContain("from './native-lane-38/client'");
    for (const wrapper of [
      'nativeBillingCommercialSubscriptions(',
      'nativeBillingCommercialSubscription(',
      'nativeBillingOverdueInvoices(',
      'nativeBillingOverdueInvoice(',
    ])
      expect(evidence).toContain(wrapper);
  });

  it('binds the wrappers to the env-configured internal client', async () => {
    const text = await client();
    expect(text).toContain('const envClient = () => createNativeLane38Client(process.env[ENV]');
    expect(text).toContain('createNativeLane38Client(raw ?? \'\', defaultTransport).watermarks(context)');
  });

  it('carries no SQL in the TypeScript bridge', async () => {
    expect((await client()).split('SELECT').length - 1).toBe(0);
  });
});
