import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const fromHere = (relative: string) => fileURLToPath(new URL(relative, import.meta.url));
const read = (relative: string) => readFileSync(fromHere(relative), 'utf8');

describe('native talent-read launcher propagation', () => {
  it('synthesizes the talent-read config in the normal dev launcher when unset', () => {
    const dev = read('../../../scripts/local/dev.ts');
    expect(dev).toContain('!process.env.ERPX_NATIVE_TALENT_READ_CONFIG && portalHoldings.length');
    expect(dev).toContain(
      'process.env.ERPX_NATIVE_TALENT_READ_CONFIG = JSON.stringify({ privateBaseUrl: portalBase.origin, timeoutMs: 10000, holdings: portalHoldings })',
    );
  });

  it('synthesizes the talent-read config for gateway app processes when unset', () => {
    const gateway = read('../../../scripts/local/workspace-gateway-runtime.ts');
    expect(gateway).toContain('!environment.ERPX_NATIVE_TALENT_READ_CONFIG && firstHolding');
    expect(gateway).toContain('childEnvironment.ERPX_NATIVE_TALENT_READ_CONFIG = JSON.stringify({');
    expect(gateway).toContain('privateBaseUrl: base.origin,');
    expect(gateway).toContain('timeoutMs: 10000,');
  });

  it('binds the synthesized name to the People hire-handoff consumer', () => {
    const consumer = read('../../../modules/people-payroll/server/src/adapters/people-handoffs.ts');
    expect(consumer).toContain('process.env.ERPX_NATIVE_TALENT_READ_CONFIG');
    expect(consumer).toContain('NATIVE_TALENT_READ_UNAVAILABLE');
  });
});
