import { afterEach, describe, expect, it, vi } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { resolve } from 'node:path';
import { canonicalDestinationLinks } from '@erpx/work-projection-ui/lib/destination-links';

vi.mock('server-only', () => ({}));
const { nativeRequest } = vi.hoisted(() => ({ nativeRequest: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));

import {
  nativeExecutiveEvidence,
  nativeNodeReferences,
} from '../../../modules/organization/server/src/adapters/native-lane-23/client';

const ROOT = process.cwd();
const RETIRED_FILE = resolve(ROOT, 'modules/organization/server/src/adapters/directory-projection-facts.ts');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

const DEV_HOLDINGS = [
  {
    origin: 'https://acme.jesadakorn.com',
    host: 'acme.jesadakorn.com',
    holdingId: 'h001',
    holdingSlug: 'acme',
  },
  {
    origin: 'https://northstar.jesadakorn.com',
    host: 'northstar.jesadakorn.com',
    holdingId: 'h002',
    holdingSlug: 'northstar',
  },
  {
    origin: 'https://erpx-internal.jesadakorn.com',
    host: 'erpx-internal.jesadakorn.com',
    holdingId: 'h003',
    holdingSlug: 'erpx',
  },
] as const;

const DEV_CONFIG = {
  privateBaseUrl: 'http://127.0.0.1:3198',
  timeoutMs: 10000,
  holdings: DEV_HOLDINGS,
};

const NATIVE_CONFIG = JSON.stringify(DEV_CONFIG);

const previousConfig = process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
const previousDirectoryConfig = process.env.ERPX_NATIVE_ORGANIZATION_DIRECTORY_CONFIG;
afterEach(() => {
  vi.unstubAllGlobals();
  nativeRequest.mockReset();
  if (previousConfig === undefined) delete process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
  else process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = previousConfig;
  if (previousDirectoryConfig === undefined) delete process.env.ERPX_NATIVE_ORGANIZATION_DIRECTORY_CONFIG;
  else process.env.ERPX_NATIVE_ORGANIZATION_DIRECTORY_CONFIG = previousDirectoryConfig;
});

const applySharedConfig = (raw: string = NATIVE_CONFIG): void => {
  process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = raw;
  delete process.env.ERPX_NATIVE_ORGANIZATION_DIRECTORY_CONFIG;
};
const jsonResponse = (payload: unknown, status = 200): Response =>
  new Response(JSON.stringify(payload), { status, headers: { 'content-type': 'application/json' } });
type TransportCall = [URL, { method?: string; headers: Record<string, string>; body?: string }, number];
const transportCall = (index = 0): TransportCall => nativeRequest.mock.calls[index] as unknown as TransportCall;

describe('native lane 23 — organization directory hierarchy', () => {
  it('retires the three adapter calls now served by the single native directory read', () => {
    const source = readFileSync(RETIRED_FILE, 'utf8');
    expect(source).not.toContain('SELECT ');
    expect(source).not.toContain('nativeDirectoryNodes');
    expect(source).not.toContain('nativeDirectoryLevels');
    expect(source).not.toContain('nativeDirectoryPositions');
  });

  it('fails closed without a native configuration', async () => {
    delete process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
    delete process.env.ERPX_NATIVE_ORGANIZATION_DIRECTORY_CONFIG;
    await expect(nativeNodeReferences({ holdingId: 'h001', holdingSlug: 'acme' }, { companyId: 'company-1' }))
      .rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_UNAVAILABLE' });
  });

  it('lane692: configuration and holdingFor are private to the bridge', () => {
    const client = readFileSync(resolve(ROOT, 'modules/organization/server/src/adapters/native-lane-23/client.ts'), 'utf8');
    expect(client).not.toContain('export function configuration');
    expect(client).not.toContain('export function holdingFor');
    expect(client).toContain('function configuration(');
    expect(client).toContain('function holdingFor(');
  });

  it('retired: TS hierarchy wrapper and validator exports are absent and the native Rust owner keeps the routes', () => {
    const client = readFileSync(resolve(ROOT, 'modules/organization/server/src/adapters/native-lane-23/client.ts'), 'utf8');
    expect(client).not.toContain('nativeDirectoryHierarchy');
    expect(client).not.toContain('export function validateNodeReferences');
    expect(client).not.toContain('export function validateExecutiveEvidence');
    const http = readFileSync(resolve(ROOT, 'modules/organization/server/src/adapters/native_lane_23/http.rs'), 'utf8');
    expect(http).toContain('/directory-hierarchy');
    expect(http).toContain('/node-references');
    expect(http).toContain('/executive-evidence');
  });

  it('accepts 1..64 holdings and rejects empty, oversized, duplicate or mismatched entries', async () => {
    const make = (count: number, override: (item: Record<string, unknown>, i: number) => Record<string, unknown> = item => item) =>
      JSON.stringify({
        ...DEV_CONFIG,
        holdings: Array.from({ length: count }, (_, i) =>
          override(
            {
              origin: `https://h${i}.example.test`,
              host: `h${i}.example.test`,
              holdingId: `id-${i}`,
              holdingSlug: `h-${i}`,
            },
            i,
          ),
        ),
      });
    const emptyPayload = { data: { node: null, units: [], attachment: null } };
    applySharedConfig(make(1));
    nativeRequest.mockResolvedValueOnce(jsonResponse(emptyPayload));
    await expect(nativeNodeReferences({ holdingId: 'id-0', holdingSlug: 'h-0' }, { companyId: 'company-1' }))
      .resolves.toEqual({ node: null, units: [], attachment: null });
    applySharedConfig(make(64));
    nativeRequest.mockResolvedValueOnce(jsonResponse(emptyPayload));
    await expect(nativeNodeReferences({ holdingId: 'id-63', holdingSlug: 'h-63' }, { companyId: 'company-1' }))
      .resolves.toEqual({ node: null, units: [], attachment: null });
    for (const raw of [
      make(0),
      make(65),
      make(2, item => ({ ...item, host: 'h0.example.test' })),
      make(2, item => ({ ...item, holdingId: 'same' })),
      make(1, item => ({ ...item, host: 'other.example.test' })),
      make(1, item => ({ ...item, companyId: '' })),
    ]) {
      applySharedConfig(raw);
      await expect(nativeNodeReferences({ holdingId: 'id-0', holdingSlug: 'h-0' }, { companyId: 'company-1' }))
        .rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_CONFIG_INVALID' });
    }
    expect(nativeRequest).toHaveBeenCalledTimes(2);
  });

  it('selects the exact Holding from actor identity, origin or host', async () => {
    applySharedConfig();
    const emptyPayload = { data: { node: null, units: [], attachment: null } };
    const cases: Array<[Parameters<typeof nativeNodeReferences>[0], string, string]> = [
      [{ holdingId: 'h003', holdingSlug: 'erpx' }, '/api/v1/holdings/erpx/organization/node-references?companyId=company-1', 'erpx-internal.jesadakorn.com'],
      [{ holdingId: 'h002', holdingSlug: 'northstar' }, '/api/v1/holdings/northstar/organization/node-references?companyId=company-1', 'northstar.jesadakorn.com'],
      [{ origin: 'https://northstar.jesadakorn.com' }, '/api/v1/holdings/northstar/organization/node-references?companyId=company-1', 'northstar.jesadakorn.com'],
      [new Headers({ host: 'acme.jesadakorn.com' }), '/api/v1/holdings/acme/organization/node-references?companyId=company-1', 'acme.jesadakorn.com'],
    ];
    for (const [index, [target, path, host]] of cases.entries()) {
      nativeRequest.mockResolvedValueOnce(jsonResponse(emptyPayload));
      await nativeNodeReferences(target, { companyId: 'company-1' });
      const [url, init] = transportCall(index);
      expect(`${url.pathname}${url.search}`).toBe(path);
      expect(init.headers['host']).toBe(host);
    }
  });

  it.each([
    ['unknown actor', { holdingId: 'h999', holdingSlug: 'ghost' }],
    ['slug mismatch', { holdingId: 'h001', holdingSlug: 'northstar' }],
    ['unknown origin', { origin: 'https://evil.example.test' }],
    ['unknown host', new Headers({ host: 'evil.example.test' })],
    ['actor/origin disagreement', { holdingId: 'h001', holdingSlug: 'acme', origin: 'https://northstar.jesadakorn.com' }],
    ['empty selector', {}],
  ])('fails closed on %s without falling back to the first Holding', async (_label, target) => {
    applySharedConfig();
    await expect(nativeNodeReferences(target, { companyId: 'company-1' }))
      .rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_TARGET_INVALID' });
    expect(nativeRequest).not.toHaveBeenCalled();
  });

});

describe('native lane 23 — organization node references', () => {
  const REF_PAYLOAD = {
    data: {
      node: { id: 'node-1', kind: 'branch', branch_id: 'node-1' },
      units: [{ id: 'node-1', name: 'Branch', kind: 'branch', branchId: null }],
      attachment: {
        company_id: 'company-1',
        branch_id: 'node-1',
        department_id: null,
        version: 3,
        kind: 'branch',
      },
    },
  };

  it('no SQL remains in the node-reference adapters and only the client is kept', () => {
    for (const file of [
      'collaboration-inbox-sources.ts',
      'iam-unit-facts.ts',
      'attachments-finance-facts.ts',
    ] as const) {
      const source = readFileSync(resolve(ROOT, 'modules/organization/server/src/adapters', file), 'utf8');
      expect(source).not.toContain('SELECT ');
      expect(source).toContain('nativeNodeReferences');
    }
  });

  it('strictly projects the native node-reference payload through the wrapper', async () => {
    applySharedConfig();
    nativeRequest.mockResolvedValueOnce(jsonResponse(REF_PAYLOAD));
    const facts = await nativeNodeReferences(
      { holdingId: 'h001', holdingSlug: 'acme' },
      { companyId: 'company-1', nodeId: 'node-1' },
    );
    expect(facts.node?.id).toBe('node-1');
    expect(facts.units[0]!.branchId).toBeNull();
    expect(facts.attachment?.version).toBe(3);
  });

  it.each([
    ['bad unit camelCase', { data: { ...REF_PAYLOAD.data, units: [{ ...REF_PAYLOAD.data.units[0], branch_id: null }] } }],
    ['duplicate unit ids', { data: { ...REF_PAYLOAD.data, units: [REF_PAYLOAD.data.units[0], REF_PAYLOAD.data.units[0]] } }],
    ['bad attachment version', { data: { ...REF_PAYLOAD.data, attachment: { ...REF_PAYLOAD.data.attachment, version: 0 } } }],
    ['missing attachment field', { data: { ...REF_PAYLOAD.data, attachment: { company_id: 'c1' } } }],
    ['unknown field', { data: { ...REF_PAYLOAD.data, extra: true } }],
  ])('fails closed on %s', async (_label, payload) => {
    applySharedConfig();
    nativeRequest.mockResolvedValueOnce(jsonResponse(payload));
    await expect(
      nativeNodeReferences(
        { holdingId: 'h001', holdingSlug: 'acme' },
        { companyId: 'company-1', nodeId: 'node-1' },
      ),
    ).rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_INVALID' });
  });

  it('fails closed on an invalid reference scope with no TS fallback', async () => {
    applySharedConfig();
    await expect(
      nativeNodeReferences(
        { holdingId: 'h001', holdingSlug: 'acme' },
        { companyId: 'bad id', nodeId: 'node-1' },
      ),
    ).rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_INVALID' });
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it('routes the reference read to the selected Holding with bounded query', async () => {
    applySharedConfig();
    nativeRequest.mockResolvedValueOnce(jsonResponse(REF_PAYLOAD));
    const facts = await nativeNodeReferences(
      { holdingId: 'h002', holdingSlug: 'northstar' },
      { companyId: 'company-1', nodeId: 'node-1' },
    );
    expect(facts).toEqual(REF_PAYLOAD.data);
    const [url, init] = transportCall();
    expect(`${url.pathname}${url.search}`).toBe(
      '/api/v1/holdings/northstar/organization/node-references?companyId=company-1&nodeId=node-1',
    );
    expect(init.headers['host']).toBe('northstar.jesadakorn.com');
  });
});

describe('native lane 23 — organization executive evidence', () => {
  const EVIDENCE_FILES = [
    'executive-connection-facts.ts',
    'executive-context-sources.ts',
    'executive-main-evidence-sources.ts',
  ] as const;

  const EVIDENCE_PAYLOAD = { data: { rows: [{ id: 'node-1', kind: 'branch', display_name: 'Branch' }] } };

  it('no SQL remains in the executive evidence adapters and only the client is kept', () => {
    for (const file of EVIDENCE_FILES) {
      const source = readFileSync(resolve(ROOT, 'modules/organization/server/src/adapters', file), 'utf8');
      expect(source).not.toContain('SELECT ');
      expect(source).toContain('nativeExecutiveEvidence');
    }
  });

  it('strictly projects the native evidence payload through the wrapper', async () => {
    applySharedConfig();
    nativeRequest.mockResolvedValueOnce(jsonResponse(EVIDENCE_PAYLOAD));
    const ok = await nativeExecutiveEvidence(
      { holdingId: 'h001', holdingSlug: 'acme' },
      { kind: 'node-evidence', companyId: 'company-1' },
    );
    expect(ok.rows).toHaveLength(1);
    nativeRequest.mockResolvedValueOnce(jsonResponse({ data: { rows: [{}] } }));
    await expect(
      nativeExecutiveEvidence({ holdingId: 'h001', holdingSlug: 'acme' }, { kind: 'node-evidence', companyId: 'company-1' }),
    ).rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_INVALID' });
    nativeRequest.mockResolvedValueOnce(jsonResponse({ data: { rows: [], extra: true } }));
    await expect(
      nativeExecutiveEvidence({ holdingId: 'h001', holdingSlug: 'acme' }, { kind: 'node-evidence', companyId: 'company-1' }),
    ).rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_INVALID' });
  });

  it('fails closed on an invalid evidence request with no TS fallback', async () => {
    applySharedConfig();
    await expect(
      nativeExecutiveEvidence({ holdingId: 'h001', holdingSlug: 'acme' }, {
        kind: 'node-evidence', companyId: 'company-1', limit: 501,
      }),
    ).rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_INVALID' });
    await expect(
      nativeExecutiveEvidence({ holdingId: 'h001', holdingSlug: 'acme' }, {
        kind: 'unsupported' as 'node-evidence', companyId: 'company-1',
      }),
    ).rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_INVALID' });
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it('fails closed locally when a single-record evidence read also carries search bounds', async () => {
    applySharedConfig();
    for (const scope of [
      { kind: 'node-evidence', companyId: 'company-1', nodeId: 'node-1', limit: 10 },
      { kind: 'node-evidence', companyId: 'company-1', nodeId: 'node-1', query: 'branch' },
      { kind: 'pending-evidence', companyId: 'company-1', nodeId: 'node-1', cursorId: 'node-2' },
    ] as const) {
      await expect(nativeExecutiveEvidence({ holdingId: 'h001', holdingSlug: 'acme' }, scope))
        .rejects.toMatchObject({ status: 503, code: 'ORGANIZATION_DIRECTORY_HIERARCHY_INVALID' });
    }
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it('allows a single-record evidence read with only a named cursor', async () => {
    applySharedConfig();
    nativeRequest.mockResolvedValueOnce(jsonResponse(EVIDENCE_PAYLOAD));
    const facts = await nativeExecutiveEvidence(
      { holdingId: 'h001', holdingSlug: 'acme' },
      { kind: 'node-evidence', companyId: 'company-1', nodeId: 'node-1', cursorName: 'evidence' },
    );
    expect(facts.rows[0]!.id).toBe('node-1');
    const [, init] = transportCall();
    expect(JSON.parse(init.body!)).toEqual({
      kind: 'node-evidence', companyId: 'company-1', nodeId: 'node-1', cursorName: 'evidence',
    });
  });

  it('posts a bounded evidence body to the selected Holding', async () => {
    applySharedConfig();
    nativeRequest.mockResolvedValueOnce(jsonResponse(EVIDENCE_PAYLOAD));
    const facts = await nativeExecutiveEvidence(
      { holdingId: 'h002', holdingSlug: 'northstar' },
      { kind: 'node-evidence', companyId: 'company-1', values: [null, 'node-1'], nodeId: 'node-2' },
    );
    expect(facts.rows[0]!.id).toBe('node-1');
    const [url, init] = transportCall();
    expect(url.pathname).toBe('/api/v1/holdings/northstar/organization/executive-evidence');
    expect(init.method).toBe('POST');
    expect(init.headers['content-type']).toBe('application/json');
    expect(JSON.parse(init.body!)).toEqual({
      kind: 'node-evidence', companyId: 'company-1', values: [null, 'node-1'], nodeId: 'node-2',
    });
    expect(init.headers['host']).toBe('northstar.jesadakorn.com');
  });

  it('preserves the exact Host, cookie, method and JSON body over a real Node loopback transport', async () => {
    const seen: { host?: string; cookie?: string; method?: string; url?: string; body: string }[] = [];
    const server = createServer((req, res) => {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', chunk => { body += chunk; });
      req.on('end', () => {
        seen.push({ host: req.headers.host, cookie: req.headers.cookie, method: req.method, url: req.url, body });
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify(EVIDENCE_PAYLOAD));
      });
    });
    await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
    try {
      const address = server.address();
      if (!address || typeof address === 'string') throw new Error('missing loopback port');
      process.env.ERPX_NATIVE_ORGANIZATION_DIRECTORY_CONFIG = JSON.stringify({
        privateBaseUrl: `http://127.0.0.1:${address.port}`,
        timeoutMs: 2000,
        holdings: DEV_HOLDINGS,
      });
      delete process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
      const actual = await vi.importActual<typeof import('@erpx/platform-runtime-server/public/native-http')>(
        '@erpx/platform-runtime-server/public/native-http',
      );
      nativeRequest.mockImplementationOnce((...args) =>
        actual.nativeRequest(...(args as Parameters<typeof actual.nativeRequest>)),
      );

      const facts = await nativeExecutiveEvidence(
        new Headers({ host: 'northstar.jesadakorn.com', cookie: 'session=loopback', origin: 'https://northstar.jesadakorn.com' }),
        { kind: 'node-evidence', companyId: 'company-1', values: [null, 'node-1'] },
      );
      expect(facts.rows[0]!.id).toBe('node-1');
      expect(seen).toHaveLength(1);
      expect(seen[0]).toMatchObject({
        host: 'northstar.jesadakorn.com',
        cookie: 'session=loopback',
        method: 'POST',
        url: '/api/v1/holdings/northstar/organization/executive-evidence',
      });
      expect(JSON.parse(seen[0]!.body)).toEqual({
        kind: 'node-evidence', companyId: 'company-1', values: [null, 'node-1'],
      });
    } finally {
      await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
    }
  });
});

describe('native holding people directory — payload parity and retirement', () => {
  /** Retired `HoldingPeopleDirectory` output from the TypeScript route. Field
   * order is preserved so serialization can be compared byte for byte with
   * `erpx-server-people_payroll::adapters::holding_directory`. */
  const fixture = {
    companies: [{ id: 'c1', slug: 'acme', name: 'Acme' }],
    nodes: [{ id: 'n1', companyId: 'c1', kind: 'company', slug: 'acme', name: 'Acme HQ', parentId: null, branchId: null }],
    levels: [{ id: 'l1', companyId: 'c1', code: 'L1', name: 'One', number: 1 }],
    positions: [{ id: 'p1', companyId: 'c1', branchId: null, departmentId: null, title: 'CEO', levelId: 'l1', reportsToPositionId: null, isCeo: true }],
    people: [{ id: 'e1', personId: 'person-1', userId: 'user-1', engagementId: 'e1', companyId: 'c1', branchId: null, departmentId: null, positionId: 'p1', legalName: 'Ada Lovelace', jobTitle: 'CEO', workEmail: 'ada@example.test', workPhone: null }],
  };

  it('returns the exact retired TypeScript payload and oracle hash', () => {
    const body = JSON.stringify(canonicalDestinationLinks({ data: fixture }));
    expect(body).toBe('{"data":{"companies":[{"id":"c1","slug":"acme","name":"Acme"}],"nodes":[{"id":"n1","companyId":"c1","kind":"company","slug":"acme","name":"Acme HQ","parentId":null,"branchId":null}],"levels":[{"id":"l1","companyId":"c1","code":"L1","name":"One","number":1}],"positions":[{"id":"p1","companyId":"c1","branchId":null,"departmentId":null,"title":"CEO","levelId":"l1","reportsToPositionId":null,"isCeo":true}],"people":[{"id":"e1","personId":"person-1","userId":"user-1","engagementId":"e1","companyId":"c1","branchId":null,"departmentId":null,"positionId":"p1","legalName":"Ada Lovelace","jobTitle":"CEO","workEmail":"ada@example.test","workPhone":null}]}}');
    expect(sha(body)).toBe('7fdd3261202ff75d9822102d8d7e7ecba59990a6793a542342ee564804a101dc');
  });

  it('retires the current TypeScript directory and retains archive and selection', () => {
    const client = readFileSync(resolve(ROOT, 'modules/organization/server/src/adapters/holding-people-directory.ts'), 'utf8');
    expect(client).not.toContain('SELECT');
    expect(client).not.toContain('.prepare(');
    expect(client).toContain('@erpx/people-payroll-server/public/people/directory-repository');
    expect(client).toContain('readArchivedPeopleDirectory');
    expect(client).toContain('readDirectorySelection');

    const repository = readFileSync(resolve(ROOT, 'modules/people-payroll/server/src/adapters/people/directory-repository.ts'), 'utf8');
    expect(repository).not.toContain('readHoldingPeopleDirectory');
    expect(repository).not.toContain('readDirectoryFacts6');
    expect(repository).toContain('readDirectoryFacts7');

    const application = readFileSync(resolve(ROOT, 'modules/people-payroll/server/src/application/directory-projection.ts'), 'utf8');
    expect(application).not.toContain('readHoldingPeopleDirectory');
    expect(application).toContain('directoryAssignmentActive');

    const facts = readFileSync(RETIRED_FILE, 'utf8');
    expect(facts).not.toContain('activeCompanyNodes');
    expect(facts).not.toContain('nativeDirectoryNodes');
    expect(facts).toContain('readDirectoryFacts10');
    expect(facts).not.toContain('SELECT ');

    const route = resolve(ROOT, 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people-public-directory/route.ts');
    expect(existsSync(route)).toBe(false);
  });

  it('pins the Rust owner SQL and its native route', () => {
    const postgres = readFileSync(resolve(ROOT, 'modules/people-payroll/server/src/adapters/holding_directory/postgres.rs'), 'utf8');
    expect(postgres).toContain('pub const PEOPLE_SQL');
    expect(postgres).toContain('p.merged_into_id IS NULL');
    expect(postgres).toContain('sqlx::query(PEOPLE_SQL)');
    expect(postgres).toContain('sqlx::query(ASSIGNMENT_ACTIVE_SQL)');
    expect(postgres).toContain('a.scope_kind=$5');

    const http = readFileSync(resolve(ROOT, 'modules/people-payroll/server/src/adapters/holding_directory/http.rs'), 'utf8');
    expect(http).toContain('/api/v1/holdings/{holding_slug}/people-public-directory');
    expect(http).toContain('work_scope');
  });
});
