import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

// Pass-3 census cut: the TypeScript forecast method on the native billing
// client had zero production consumers (only this transport test called it),
// so it is deleted. The Rust owner route and domain payload are the authority.
const ts = (path: string) =>
  readFile(new URL(`../../../modules/billing/server/src/${path}`, import.meta.url), 'utf8');

describe('native billing forecast surface', () => {
  it('carries no forecast reader in the TypeScript client or page', async () => {
    const adapter = await ts('adapters/native-billing.ts');
    expect(adapter).not.toContain('forecastData');
    expect(adapter).not.toContain('FORECAST_KEYS');
    expect(adapter).not.toContain('const forecast = async');
    expect(adapter).not.toContain('SeatForecastBaseline');
    const page = await ts('public/native-billing-page.ts');
    expect(page).not.toContain('.forecast(');
  });

  it('registers the forecast route and baseline payload in Rust', async () => {
    const http = await ts('adapters/forecast_http.rs');
    expect(http).toContain('/api/v1/holdings/{holding_slug}/billing/forecast');
    expect(http).toContain('billing_forecast_router');
    const domain = await ts('domain/forecast_read.rs');
    expect(domain).toContain('pub struct SeatForecastBaseline');
    expect(domain).toContain('deny_unknown_fields');
    // Pass-3 census cut: the TS public native-billing barrel is retired;
    // the Rust owner route above is the sole forecast surface.
    await expect(ts('public/native-billing.ts')).rejects.toThrow();
  });
});
