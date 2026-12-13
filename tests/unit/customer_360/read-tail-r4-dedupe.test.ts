import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { nativeC360ReadStatement } from '../../../modules/customer-360/server/src/adapters/native-customer-360-read';

const root = resolve(__dirname, '../../../modules/customer-360/server/src');
const src = (name: string) => readFileSync(resolve(root, 'adapters', name), 'utf8');
const KEY = 'ERPX_NATIVE_CUSTOMER_360_READ_CONFIG';

type Holding = Record<string, unknown>;
const holding = (overrides: Holding = {}): Holding => ({
  origin: 'https://acme.example.com',
  holdingSlug: 'acme',
  holdingId: 'h001',
  companyId: 'company',
  ...overrides,
});
const rawConfig = (overrides: Record<string, unknown> = {}) =>
  JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44998',
    timeoutMs: 1000,
    holdings: [holding()],
    ...overrides,
  });

async function withConfig(raw: string | undefined, run: () => Promise<void>) {
  const previous = process.env[KEY];
  if (raw === undefined) delete process.env[KEY];
  else process.env[KEY] = raw;
  try {
    await run();
  } finally {
    if (previous === undefined) delete process.env[KEY];
    else process.env[KEY] = previous;
  }
}

const send = async () =>
  new Response(JSON.stringify({ data: { statement: { sql: 'SELECT 1', values: [] } } }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
const plan = () => nativeC360ReadStatement('c360_rd_portal_package_obligations', ['company'], send);

describe('Customer 360 read-tail r4: read-bridge config/guard dedupe into native-transport', () => {
  it('delegates to the canonical transport: one copy of guards, port policy and slug rule', () => {
    const bridge = src('native-customer-360-read.ts');
    const transport = src('native-transport.ts');
    expect(bridge).toContain("from './native-transport'");
    expect(bridge).toContain('nativeTransportConfiguration(raw, () => invalid()');
    expect(bridge).not.toContain('const object = (value: unknown)');
    expect(bridge).not.toContain('const text = (value: unknown');
    expect(bridge).not.toContain('[3000, 3001, 3100');
    expect(bridge).not.toContain('^[a-z0-9_-]{1,128}$');
    expect(bridge).not.toContain('Number.isSafeInteger(value.timeoutMs)');
    // The read bridge keeps only its stricter post-checks on the shared shape.
    expect(bridge).toContain('text(holding.holdingId, 200)');
    expect(bridge).toContain('text(holding.companyId, 200)');
    expect(bridge).toContain('slugs.has(holding.holdingSlug as string)');
    // Canonical single copies in native-transport.
    expect(transport.match(/export function nativeTransportConfiguration\(/g) ?? []).toHaveLength(1);
    expect(transport.match(/\[3000, 3001, 3100/g) ?? []).toHaveLength(1);
    expect(transport).toContain('export const isObject');
    expect(transport).toContain('export const isText');
    expect(src('native-notes.ts')).toContain("from './native-transport'");
    expect(src('native-executive-customer-activity.ts')).toContain("from './native-transport'");
  });

  it('census: SELECT-space stays 0 and the only SELECT word is the bridge lock-forbidden token', () => {
    let space = 0;
    let word = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          space += (text.match(/SELECT /g) ?? []).length;
          word += (text.match(/SELECT\b/g) ?? []).length;
        }
      }
    };
    walk(root);
    expect(space).toBe(0);
    expect(word).toBe(1);
  });

  it('valid config still plans; unset and malformed config fail closed', async () => {
    await withConfig(rawConfig(), async () => {
      await expect(plan()).resolves.toEqual({ sql: 'SELECT 1', values: [] });
    });
    await withConfig(undefined, async () => {
      await expect(plan()).rejects.toThrow('CUSTOMER_360_NATIVE_READ_UNAVAILABLE');
    });
    await withConfig('{', async () => {
      await expect(plan()).rejects.toThrow('CUSTOMER_360_NATIVE_READ_INVALID');
    });
  });

  it('shared strict bounds preserved: ports, timeout, slug, origins, uniqueness', async () => {
    const rejected: Array<Record<string, unknown>> = [
      { privateBaseUrl: 'http://127.0.0.1:3100' },
      { privateBaseUrl: 'http://127.0.0.1:3200' },
      { privateBaseUrl: 'http://127.0.0.1:3299' },
      { privateBaseUrl: 'https://127.0.0.1:44998' },
      { timeoutMs: 249 },
      { timeoutMs: 30001 },
      { timeoutMs: 1000.5 },
      { holdings: [] },
      { holdings: [holding({ holdingSlug: 'ACME' })] },
      { holdings: [holding({ holdingSlug: 'a'.repeat(129) })] },
      { holdings: [holding({ origin: 'http://acme.example.com' })] },
      { holdings: [holding({ origin: 'https://acme.example.com/' })] },
      {
        holdings: [
          holding(),
          holding({ origin: 'https://other.example.com' }),
        ],
      },
      {
        holdings: [
          holding(),
          holding({ origin: 'https://acme.example.com', holdingSlug: 'other' }),
        ],
      },
      { portalHoldingSlug: 'missing' },
    ];
    for (const overrides of rejected) {
      await withConfig(rawConfig(overrides), async () => {
        await expect(plan()).rejects.toThrow();
      });
    }
    await withConfig(rawConfig({ timeoutMs: 250 }), async () => {
      await expect(plan()).resolves.toEqual({ sql: 'SELECT 1', values: [] });
    });
    await withConfig(rawConfig({ timeoutMs: 30000 }), async () => {
      await expect(plan()).resolves.toEqual({ sql: 'SELECT 1', values: [] });
    });
    await withConfig(rawConfig({ portalHoldingSlug: 'acme' }), async () => {
      await expect(plan()).resolves.toEqual({ sql: 'SELECT 1', values: [] });
    });
  });

  it('read-bridge stricter 200-byte bounds preserved (shared shape allows 4096)', async () => {
    await withConfig(rawConfig({ holdings: [holding({ holdingId: 'h'.repeat(201) })] }), async () => {
      await expect(plan()).rejects.toThrow('CUSTOMER_360_NATIVE_READ_INVALID');
    });
    await withConfig(rawConfig({ holdings: [holding({ holdingId: 'h'.repeat(200) })] }), async () => {
      await expect(plan()).resolves.toEqual({ sql: 'SELECT 1', values: [] });
    });
    await withConfig(rawConfig({ holdings: [holding({ companyId: 'c'.repeat(201) })] }), async () => {
      await expect(plan()).rejects.toThrow('CUSTOMER_360_NATIVE_READ_INVALID');
    });
    const noCompany = holding();
    delete noCompany.companyId;
    await withConfig(rawConfig({ holdings: [noCompany] }), async () => {
      await expect(plan()).rejects.toThrow('CUSTOMER_360_NATIVE_READ_INVALID');
    });
  });
});
