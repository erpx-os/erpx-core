import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const owner = resolve(__dirname, '../../../modules/crm/server/src');

/** wave16 lane273: TS crmForecast retired with zero prod consumers; the Rust
 * successor in domain/workspace_detail.rs owns per-opportunity half-up
 * weighting (see its forecast_weights_half_up_skips_lost_and_never_mixes_currencies
 * test for the exact totals). Pin TS absence and the Rust successor here. */
describe('crm forecast retired to Rust', () => {
  test('TS forecast modules are absent; Rust successor owns the weighting', () => {
    expect(existsSync(resolve(owner, 'domain/crm-forecast.ts'))).toBe(false);
    expect(existsSync(resolve(owner, 'public/rules/crm-forecast.ts'))).toBe(false);
    const rust = readFileSync(resolve(owner, 'domain/workspace_detail.rs'), 'utf8');
    expect(rust).toContain('Exact successor of the retained TypeScript `crmForecast`');
    expect(rust).toContain('forecast_weights_half_up_skips_lost_and_never_mixes_currencies');
    expect(rust).toContain('weighted_minor');
  });
});
