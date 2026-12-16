import { readFileSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import {
  nativeLane24AccessNodes,
  nativeLane24BranchOptions,
  nativeLane24LevelActive,
  nativeLane24MarketLevels,
  nativeLane24PositionByLevel,
  nativeLane24PosBranchOptions,
  nativeLane24WorkspaceLevels,
  nativeLane24WorkspacePositions,
} from '../../../modules/organization/server/src/adapters/native-lane-24/client';
import { peopleEvaluationOrganizationFacts } from '../../../modules/organization/server/src/adapters/people-evaluation-facts';
import { peopleAccessNodes } from '../../../modules/organization/server/src/adapters/people-access-nodes';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const HOLDINGS = [
  { origin: 'https://acme.jesadakorn.com', host: 'acme.jesadakorn.com', holdingId: 'h001', holdingSlug: 'acme', companyId: 'acme-company' },
  { origin: 'https://northstar.jesadakorn.com', host: 'northstar.jesadakorn.com', holdingId: 'h002', holdingSlug: 'northstar', companyId: 'northstar-company' },
  { origin: 'https://erpx-internal.jesadakorn.com', host: 'erpx-internal.jesadakorn.com', holdingId: 'h003', holdingSlug: 'erpx', companyId: 'erpx-company' },
];
const CONFIG = 'ERPX_NATIVE_ORGANIZATION_LANE24_CONFIG';
const config = (base: string, holdings: unknown = HOLDINGS) => JSON.stringify({
  privateBaseUrl: base, timeoutMs: 1000, holdings,
});
const acme = { holdingId: 'h001', holdingSlug: 'acme' };

type Capture = { headers: Record<string, unknown>; url?: string; body: string };
let server: Server | undefined;
afterEach(() => {
  server?.close();
  server = undefined;
  vi.restoreAllMocks();
  delete process.env[CONFIG];
});

async function listen(handler: (req: Capture) => { status: number; value: unknown }): Promise<string> {
  server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', chunk => chunks.push(Buffer.from(chunk)));
    req.on('end', () => {
      const result = handler({
        headers: req.headers,
        url: req.url,
        body: Buffer.concat(chunks).toString('utf8'),
      });
      res.writeHead(result.status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(result.value));
    });
  });
  await new Promise<void>(resolve => server!.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('no listener');
  return `http://127.0.0.1:${address.port}`;
}

const data = (value: Record<string, unknown>) => ({ data: value });


describe('native lane-24 organization transport', () => {
  it('lane627: kind consts are private to the bridge and carry their wire literals', () => {
    const bridge = readFileSync(resolve(__dirname, '../../../modules/organization/server/src/adapters/native-lane-24/client.ts'), 'utf8');
    for (const [name, literal] of [
      ['LANE24_EVAL_POSITION_BY_LEVEL', 'eval_position_by_level'],
      ['LANE24_EVAL_LEVEL_ACTIVE', 'eval_level_active'],
      ['LANE24_EVAL_WORKSPACE_POSITIONS', 'eval_workspace_positions'],
      ['LANE24_EVAL_WORKSPACE_LEVELS', 'eval_workspace_levels'],
      ['LANE24_EVAL_MARKET_LEVELS', 'eval_market_levels'],
      ['LANE24_ORG_ACCESS_NODES', 'org_access_nodes'],
      ['LANE24_ORG_BRANCH_OPTIONS_ALL', 'org_branch_options_all'],
      ['LANE24_ORG_BRANCH_OPTIONS_SCOPED', 'org_branch_options_scoped'],
      ['LANE24_ORG_BRANCH_OPTIONS_POS', 'org_branch_options_pos'],
    ] as const) {
      expect(bridge, name).not.toContain(`export const ${name} =`);
      expect(bridge, name).toContain(`const ${name} = '${literal}';`);
    }
  });

  it('fails closed when the native transport is not configured or misconfigured', async () => {
    await expect(nativeLane24MarketLevels(acme, 'acme-company')).rejects.toMatchObject({
      status: 503, code: 'ORGANIZATION_LANE24_UNAVAILABLE',
    });
    process.env[CONFIG] = JSON.stringify({ privateBaseUrl: 'https://example.com', timeoutMs: 5, holdings: [] });
    await expect(nativeLane24MarketLevels(acme, 'acme-company')).rejects.toMatchObject({
      status: 503, code: 'ORGANIZATION_LANE24_CONFIG_INVALID',
    });
  });

  it('lane692: configuration, holdingFor, validateFacts and Lane24Target are private to the bridge', () => {
    const bridge = readFileSync(resolve(__dirname, '../../../modules/organization/server/src/adapters/native-lane-24/client.ts'), 'utf8');
    expect(bridge).not.toContain('export function configuration');
    expect(bridge).not.toContain('export function holdingFor');
    expect(bridge).not.toContain('export function validateFacts');
    expect(bridge).not.toContain('export type Lane24Target');
    expect(bridge).toContain('function configuration(');
    expect(bridge).toContain('function holdingFor(');
    expect(bridge).toContain('function validateFacts(');
    expect(bridge).toContain('type Lane24Target =');
  });

  it('resolves one holding by WorkContext or browser headers with no default', async () => {
    process.env[CONFIG] = config('http://127.0.0.1:3198');
    const urls: Array<{ url: string; host: string | undefined }> = [];
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      urls.push({ url: String(input), host: new Headers(init?.headers as HeadersInit | undefined).get('host') ?? undefined });
      return new Response(JSON.stringify(data({ kind: 'eval_market_levels', rows: [] })), { status: 200, headers: { 'content-type': 'application/json' } });
    });
    await expect(nativeLane24MarketLevels({ holdingId: 'h002', holdingSlug: 'northstar' }, 'northstar-company')).resolves.toEqual([]);
    await expect(nativeLane24MarketLevels(new Headers({ origin: 'https://erpx-internal.jesadakorn.com' }), 'erpx-company')).resolves.toEqual([]);
    await expect(nativeLane24MarketLevels(new Headers({ host: 'acme.jesadakorn.com:443' }), 'acme-company')).resolves.toEqual([]);
    await expect(nativeLane24MarketLevels({ host: 'northstar.jesadakorn.com' }, 'northstar-company')).resolves.toEqual([]);
    expect(urls).toEqual([
      { url: 'http://127.0.0.1:3198/api/v1/holdings/northstar/organization/lane24/evaluation-facts', host: 'northstar.jesadakorn.com' },
      { url: 'http://127.0.0.1:3198/api/v1/holdings/erpx/organization/lane24/evaluation-facts', host: 'erpx-internal.jesadakorn.com' },
      { url: 'http://127.0.0.1:3198/api/v1/holdings/acme/organization/lane24/evaluation-facts', host: 'acme.jesadakorn.com' },
      { url: 'http://127.0.0.1:3198/api/v1/holdings/northstar/organization/lane24/evaluation-facts', host: 'northstar.jesadakorn.com' },
    ]);
    for (const target of [
      {},
      new Headers(),
      { holdingId: 'h404', holdingSlug: 'ghost' },
      { holdingId: 'h001', holdingSlug: 'acme', origin: 'https://northstar.jesadakorn.com' },
    ]) {
      await expect(nativeLane24MarketLevels(target, 'acme-company')).rejects.toMatchObject({
        status: 503, code: 'ORGANIZATION_LANE24_TARGET_INVALID',
      });
    }
    expect(urls).toHaveLength(4);
  });

  it('accepts the exact development env JSON', async () => {
    const raw = '{"privateBaseUrl":"http://127.0.0.1:3198","timeoutMs":10000,"holdings":[' +
      '{"origin":"https://acme.jesadakorn.com","host":"acme.jesadakorn.com","holdingId":"h001","holdingSlug":"acme"},' +
      '{"origin":"https://northstar.jesadakorn.com","host":"northstar.jesadakorn.com","holdingId":"h002","holdingSlug":"northstar"},' +
      '{"origin":"https://erpx-internal.jesadakorn.com","host":"erpx-internal.jesadakorn.com","holdingId":"h003","holdingSlug":"erpx"}' +
      ']}';
    expect(JSON.parse(raw).holdings.map((holding: { holdingId: string }) => holding.holdingId)).toEqual(['h001', 'h002', 'h003']);
    process.env[CONFIG] = raw;
    let url = '';
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      url = String(input);
      return new Response(JSON.stringify(data({ kind: 'eval_market_levels', rows: [] })), { status: 200, headers: { 'content-type': 'application/json' } });
    });
    await expect(nativeLane24MarketLevels({ holdingId: 'h002', holdingSlug: 'northstar' }, 'northstar-company')).resolves.toEqual([]);
    expect(url).toBe('http://127.0.0.1:3198/api/v1/holdings/northstar/organization/lane24/evaluation-facts');
  });

  it('rejects invalid 1..64 holding configurations', async () => {
    const invalid = 'ORGANIZATION_LANE24_CONFIG_INVALID';
    const dup = [...HOLDINGS, { ...HOLDINGS[0], holdingId: 'h004' }];
    for (const raw of [
      config('http://127.0.0.1:3198', []),
      config('http://127.0.0.1:3198', Array(65).fill(HOLDINGS[0])),
      config('http://127.0.0.1:3198', [{ ...HOLDINGS[0], origin: 'http://acme.jesadakorn.com' }]),
      config('http://127.0.0.1:3198', [{ ...HOLDINGS[0], holdingSlug: 'Acme' }]),
      config('http://127.0.0.1:3198', dup),
    ]) {
      process.env[CONFIG] = raw;
      await expect(nativeLane24MarketLevels(acme, 'acme-company')).rejects.toMatchObject({ status: 503, code: invalid });
    }
  });

  it('sends only kind, Company scope and bounded ids, selected from the holding', async () => {
    const seen: Capture[] = [];
    const replies: Record<string, Record<string, unknown>> = {
      ['eval_position_by_level']: { kind: 'eval_position_by_level', row: { id: 'p1' } },
      ['eval_level_active']: { kind: 'eval_level_active', exists: true },
      ['eval_workspace_positions']: { kind: 'eval_workspace_positions', rows: [{ id: 'p1', title: 'Engineer', level_id: 'l1' }] },
      ['eval_workspace_levels']: { kind: 'eval_workspace_levels', rows: [{ id: 'l1', name: 'L1' }] },
      ['eval_market_levels']: { kind: 'eval_market_levels', rows: [{ id: 'l1' }] },
      ['org_access_nodes']: { kind: 'org_access_nodes', rows: [{ id: 'n1', parent_id: null, kind: 'branch', display_name: 'Main', status: 'active' }] },
      ['org_branch_options_all']: { kind: 'org_branch_options_all', rows: [{ id: 'b1', name: 'Main' }] },
      ['org_branch_options_scoped']: { kind: 'org_branch_options_scoped', rows: [{ id: 'b1', name: 'Main' }] },
      ['org_branch_options_pos']: { kind: 'org_branch_options_pos', rows: [{ id: 'b1', name: 'Main' }] },
    };
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      seen.push({
        url: String(input),
        headers: Object.fromEntries(new Headers(init?.headers as HeadersInit | undefined).entries()),
        body: String(init?.body ?? ''),
      });
      const kind = (JSON.parse(String(init?.body)) as { kind: string }).kind;
      return new Response(JSON.stringify(data(replies[kind]!)), {
        status: 200, headers: { 'content-type': 'application/json' },
      });
    });
    process.env[CONFIG] = config('http://127.0.0.1:3198');
    await expect(nativeLane24PositionByLevel(acme, 'acme-company', 'p1', 'l1')).resolves.toEqual({ id: 'p1' });
    await expect(nativeLane24LevelActive(acme, 'acme-company', 'l1')).resolves.toEqual({ one: 1 });
    await expect(nativeLane24WorkspacePositions(acme, 'acme-company')).resolves.toEqual([{ id: 'p1', title: 'Engineer', level_id: 'l1' }]);
    await expect(nativeLane24WorkspaceLevels(acme, 'acme-company')).resolves.toEqual([{ id: 'l1', name: 'L1' }]);
    await expect(nativeLane24MarketLevels(acme, 'acme-company')).resolves.toEqual([{ id: 'l1' }]);
    await expect(nativeLane24AccessNodes(acme, 'acme-company')).resolves.toEqual([
      { id: 'n1', parent_id: null, kind: 'branch', display_name: 'Main', status: 'active' },
    ]);
    await expect(nativeLane24BranchOptions(acme, 'acme-company')).resolves.toEqual([{ id: 'b1', name: 'Main' }]);
    await expect(nativeLane24BranchOptions(acme, 'acme-company', 'b1')).resolves.toEqual([{ id: 'b1', name: 'Main' }]);
    await expect(nativeLane24PosBranchOptions(acme, 'acme-company', null, null)).resolves.toEqual([{ id: 'b1', name: 'Main' }]);
    expect(seen).toHaveLength(9);
    for (const req of seen) {
      expect(new URL(req.url!).pathname).toBe('/api/v1/holdings/acme/organization/lane24/evaluation-facts');
      expect(req.headers.host).toBe('acme.jesadakorn.com');
      expect(req.headers.origin).toBe('https://acme.jesadakorn.com');
      expect(req.headers['x-erpx-context-company']).toBe('acme-company');
      expect(Object.keys(JSON.parse(req.body) as object).sort()).toEqual(['kind', 'values']);
    }
    expect(JSON.parse(seen[0]!.body)).toEqual({ kind: 'eval_position_by_level', values: ['p1', 'l1'] });
    expect(JSON.parse(seen[5]!.body)).toEqual({ kind: 'org_access_nodes', values: [] });
    expect(JSON.parse(seen[6]!.body)).toEqual({ kind: 'org_branch_options_all', values: [] });
    expect(JSON.parse(seen[7]!.body)).toEqual({ kind: 'org_branch_options_scoped', values: ['b1'] });
    expect(JSON.parse(seen[8]!.body)).toEqual({ kind: 'org_branch_options_pos', values: [null, null] });
  });

  it('routes a different WorkContext to its own registered holding', async () => {
    let url = '';
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      url = String(input);
      return new Response(JSON.stringify(data({ kind: 'eval_market_levels', rows: [] })), {
        status: 200, headers: { 'content-type': 'application/json' },
      });
    });
    process.env[CONFIG] = config('http://127.0.0.1:3198');
    await nativeLane24MarketLevels({ holdingId: 'h003', holdingSlug: 'erpx' }, 'erpx-company');
    expect(url).toContain('/api/v1/holdings/erpx/organization/lane24/evaluation-facts');
  });

  it('returns null for an absent row and false for an absent level', async () => {
    const base = await listen(req => {
      const kind = (JSON.parse(req.body) as { kind: string }).kind;
      const value = kind === 'eval_position_by_level' ? { kind, row: null } : { kind, exists: false };
      return { status: 200, value: data(value) };
    });
    process.env[CONFIG] = config(base);
    await expect(nativeLane24PositionByLevel(acme, 'acme-company', 'p1', 'l1')).resolves.toBeNull();
    await expect(nativeLane24LevelActive(acme, 'acme-company', 'l1')).resolves.toBeNull();
  });

  it('rejects a mismatched or malformed payload', async () => {
    const badReplies: unknown[] = [
      { data: { kind: 'eval_market_levels', rows: [{ id: 1 }] } },
      { data: { kind: 'eval_market_levels', rows: [{ id: 'l1' }], exists: true } },
      { data: { kind: 'drop_table', rows: [] } },
      { data: { kind: 'org_access_nodes', rows: [{ id: 'n1', parent_id: 7, kind: 'branch', display_name: null, status: 'active' }] } },
      { data: null },
    ];
    for (const value of badReplies) {
      const base = await listen(() => ({ status: 200, value }));
      process.env[CONFIG] = config(base);
      await expect(nativeLane24MarketLevels(acme, 'acme-company')).rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_LANE24_INVALID' });
      server?.close();
      server = undefined;
    }
  });

  it('fails closed on a non-200 reply and on a transport error', async () => {
    const base = await listen(() => ({ status: 503, value: { error: { code: 'X' } } }));
    process.env[CONFIG] = config(base);
    await expect(nativeLane24MarketLevels(acme, 'acme-company')).rejects.toMatchObject({ status: 503 });
    server?.close();
    server = undefined;
    process.env[CONFIG] = config('http://127.0.0.1:1');
    await expect(nativeLane24MarketLevels(acme, 'acme-company')).rejects.toMatchObject({ status: 503 });
  });

  it('keeps owner-local adapters thin and selects the holding from an explicit actor', async () => {
    const actor = { holdingId: 'h001', holdingSlug: 'acme', companyId: 'acme-company' };
    const base = await listen(() => ({ status: 200, value: data({ kind: 'eval_market_levels', rows: [{ id: 'l1' }] }) }));
    process.env[CONFIG] = config(base);
    const facts = peopleEvaluationOrganizationFacts({} as SqlDatabase, actor);
    await expect(facts.readImportEvaluationMarketLevels('acme-company')).resolves.toEqual({
      results: [{ id: 'l1' }], success: true, meta: { changes: 0, duration: 0 },
    });
    server?.close();

    const base2 = await listen(() => ({ status: 200, value: data({ kind: 'org_access_nodes', rows: [{ id: 'n1', parent_id: null, kind: 'branch', display_name: 'Main', status: 'active' }] }) }));
    process.env[CONFIG] = config(base2);
    await expect(peopleAccessNodes({} as SqlDatabase, 'acme-company', actor)).resolves.toEqual([
      { id: 'n1', parent_id: null, kind: 'branch', display_name: 'Main', status: 'active' },
    ]);
    server?.close();

    // No ambient target: the adapters fail closed instead of reading request state.
    process.env[CONFIG] = config(base2);
    await expect(peopleAccessNodes({} as SqlDatabase, 'acme-company')).rejects.toMatchObject({
      status: 503, code: 'ORGANIZATION_LANE24_TARGET_INVALID',
    });
  });
});
