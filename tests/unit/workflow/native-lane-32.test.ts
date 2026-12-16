import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

import { nativeWorkflowLane32Configuration } from '../../../modules/workflow/server/src/adapters/native-lane-32/client';

const holding = (overrides: Record<string, unknown> = {}) => ({
  origin: 'https://acme.example.com',
  host: 'acme.example.com',
  holdingId: 'h001',
  holdingSlug: 'acme',
  ...overrides,
});
const northstar = holding({
  origin: 'https://northstar.example.com',
  host: 'northstar.example.com',
  holdingId: 'h002',
  holdingSlug: 'northstar',
});
const configRaw = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:44995',
  timeoutMs: 1000,
  holdings: [holding(), northstar],
});
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const sourceOf = (relative: string) =>
  readFile(new URL(`../../../modules/workflow/server/src/${relative}`, import.meta.url), 'utf8');

const fails = (run: () => unknown, code: string) => {
  try {
    run();
  } catch (error) {
    expect(error).toMatchObject({ status: 503, code });
    return;
  }
  throw new Error(`expected ApiError ${code}`);
};

/** Exact registered development configuration (Holding registry IDs/hosts). */
export const DEV_LANE32_CONFIG_JSON = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:3198',
  timeoutMs: 10000,
  holdings: [
    { holdingId: 'h001', holdingSlug: 'acme', host: 'acme.jesadakorn.com', origin: 'https://acme.jesadakorn.com' },
    { holdingId: 'h002', holdingSlug: 'northstar', host: 'northstar.jesadakorn.com', origin: 'https://northstar.jesadakorn.com' },
    { holdingId: 'h003', holdingSlug: 'erpx', host: 'erpx-internal.jesadakorn.com', origin: 'https://erpx-internal.jesadakorn.com' },
  ],
});

const SOURCE_SQL = 'SELECT count(*)::int count FROM outbox_events WHERE dead_letter_at IS NOT NULL';
const EXECUTED_SQL = 'SELECT count(*)::bigint count FROM outbox_events WHERE dead_letter_at IS NOT NULL';

describe('native lane-32 Workflow failed-metrics client', () => {
  it('accepts the exact registered dev config on 127.0.0.1:3198', () => {
    const cfg = nativeWorkflowLane32Configuration(DEV_LANE32_CONFIG_JSON);
    expect(cfg.base).toBe('http://127.0.0.1:3198');
    expect(cfg.timeoutMs).toBe(10000);
    expect(cfg.holdings.map(held => [held.holdingId, held.holdingSlug, held.host])).toEqual([
      ['h001', 'acme', 'acme.jesadakorn.com'],
      ['h002', 'northstar', 'northstar.jesadakorn.com'],
      ['h003', 'erpx', 'erpx-internal.jesadakorn.com'],
    ]);
  });

  it('accepts only registered, distinct private Holding targets', () => {
    const cfg = nativeWorkflowLane32Configuration(configRaw);
    expect(cfg.holdings).toHaveLength(2);
    expect(cfg.holdings[1]).toMatchObject({
      host: 'northstar.example.com',
      holdingSlug: 'northstar',
      origin: 'https://northstar.example.com',
    });
    fails(() => nativeWorkflowLane32Configuration(''), 'WORKFLOW_FAILED_METRICS_READ_UNAVAILABLE');
    for (const raw of [
      'not json',
      JSON.stringify({ ...JSON.parse(configRaw), privateBaseUrl: 'http://127.0.0.1:3100' }),
      JSON.stringify({ ...JSON.parse(configRaw), privateBaseUrl: 'http://localhost:44995' }),
      JSON.stringify({ ...JSON.parse(configRaw), holdings: [] }),
      JSON.stringify({ ...JSON.parse(configRaw), holdings: [holding(), holding()] }),
      JSON.stringify({ ...JSON.parse(configRaw), holdings: [holding({ origin: 'http://acme.example.com' })] }),
      JSON.stringify({ ...JSON.parse(configRaw), timeoutMs: 249 }),
    ]) {
      fails(() => nativeWorkflowLane32Configuration(raw), 'WORKFLOW_FAILED_METRICS_READ_CONFIG_INVALID');
    }
  });

  it('keeps Holding selection and reply validation client-local with fail-closed codes', async () => {
    const client = await sourceOf('adapters/native-lane-32/client.ts');
    // Intra-file helpers only: no prod importer, so no exported surface.
    expect(client).toContain('function selectHolding(');
    expect(client).not.toContain('export function selectHolding');
    expect(client).toContain('function createFailedMetricsClient(');
    expect(client).not.toContain('export function createFailedMetricsClient');
    expect(client).toContain('function readFailedMetricsReply(');
    expect(client).not.toContain('export function readFailedMetricsReply');
    // No positional fallback and no partial WorkContext: absent scope fails closed.
    expect(client).toContain('WORKFLOW_FAILED_METRICS_AUTHORITY_INVALID');
    expect(client).toContain('WORKFLOW_FAILED_METRICS_READ_RESPONSE_INVALID');
    expect(client).toContain('WORKFLOW_FAILED_METRICS_READ_UNAVAILABLE');
    // Live read forwards only the selected Holding's registered host and origin.
    expect(client).toContain('createFailedMetricsClient(cfg, httpGet)(selector)');
    expect(client).toContain('/workflow/inbox-failed-metrics');
    expect(client).toContain('host: holding.host');
    expect(client).toContain('origin: holding.origin');
  });

  it('pins the bounded count invariant on the Rust owner', async () => {
    const domain = await sourceOf('adapters/native_lane_32/domain.rs');
    expect(domain).toContain('pub struct FailedMetrics');
    expect(domain).toContain('pub fn new(count: i64)');
    expect(domain).toContain('if count < 0');
    expect(domain).toContain('{"count":7}');
    const application = await sourceOf('adapters/native_lane_32/application.rs');
    expect(application).toContain('pub struct ReadFailedMetrics');
    expect(application).toContain('FailedMetrics::new(count)');
    const http = await sourceOf('adapters/native_lane_32/http.rs');
    expect(http).toContain('/api/v1/holdings/{holding_slug}/workflow/inbox-failed-metrics');
    const postgres = await sourceOf('adapters/native_lane_32/postgres.rs');
    expect(postgres).toContain(SOURCE_SQL);
    expect(postgres).toContain(EXECUTED_SQL);
  });
});

describe('native lane-32 SQL/result oracle and TS cutover', () => {
  it('pins the retired SQL, the executed SQL and the result shape hashes', () => {
    expect(sha(SOURCE_SQL)).toBe('a52f4892742a611e26e2ee0d4247bbba65e48e00a9f726485114eea6f104976f');
    expect(sha(EXECUTED_SQL)).toBe('4a255c8faf3a8c8a049719a6818ff7f0e5041e12ed6722cfb664337572d21329');
    expect(sha(JSON.stringify({ count: 3 }))).toBe('0c07187ea6d064441225b3cba26a7b1e8bc702fcf332b457dae8e26892ba68a6');
    expect(EXECUTED_SQL).toContain('dead_letter_at IS NOT NULL');
    expect(EXECUTED_SQL).not.toContain('?');
  });

  it('removes the retired SQL from the switched owner adapter', async () => {
    const source = await readFile(
      new URL('../../../modules/workflow/server/src/adapters/collaboration-inbox-sources.ts', import.meta.url),
      'utf8',
    );
    expect(source).not.toContain(SOURCE_SQL);
    expect(source).not.toContain('outbox_events');
    expect(source).not.toContain('.prepare(');
    expect(source).toContain("from './native-lane-32/client'");
  });

  it('routes the live read through the native client with no local SQL', async () => {
    const read = vi.fn(async () => ({ count: 3 }));
    vi.resetModules();
    vi.doMock('../../../modules/workflow/server/src/adapters/native-lane-32/client', () => ({
      nativeInboxFailedMetrics: read,
    }));
    try {
      const { collaborationInboxSources } = await import(
        '../../../modules/workflow/server/src/adapters/collaboration-inbox-sources'
      );
      const prepare = vi.fn();
      const db = { prepare } as never;
      expect(await collaborationInboxSources(db).failedMetrics()).toEqual({ count: 3 });
      expect(read).toHaveBeenCalledWith(db, undefined);
      const scope = { holdingId: 'h002', holdingSlug: 'northstar' };
      expect(await collaborationInboxSources(db, scope).failedMetrics()).toEqual({ count: 3 });
      expect(read).toHaveBeenLastCalledWith(db, scope);
      expect(prepare).not.toHaveBeenCalled();
    } finally {
      vi.doUnmock('../../../modules/workflow/server/src/adapters/native-lane-32/client');
      vi.resetModules();
    }
  });
});
