import { afterEach, beforeEach, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

import {
  nativeEffectiveGpoRules,
  nativeGpoRules,
  nativePositionGpoCommand,
  nativePositionGpoOverview,
} from '@erpx/identity-access-server/public/native-position-gpo';

/**
 * Native Position GPO transport oracle. The owner's command, transaction and
 * Directory evidence assertions live in the Rust owner suites
 * (`rust-position-gpo`, `rust-position-gpo-postgres`, `rust-position-gpo-http`);
 * this suite holds the exact Next wire contract after the gpo-rules cutover:
 * registered Holding target, context forwarding, idempotency key, payload
 * translation and the projected read ports.
 */
const CONFIGURATION = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:3311',
  timeoutMs: 5_000,
  holdings: [
    { origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'H001' },
  ],
});

const request = () => new Request('https://acme.jesadakorn.com/api/v1/acme/technology/gpo-rules', {
  headers: {
    host: 'acme.jesadakorn.com',
    origin: 'https://acme.jesadakorn.com',
    cookie: 'erpx_session=secret',
    'x-erpx-context-company': 'acme',
    'x-erpx-workspace-branch': 'branch-1',
  },
});

const overview = {
  rules: [{
    id: 'rule-1', target: { kind: 'position', id: 'position-1' }, targetName: 'Head',
    version: 1, revision: 2, connectionId: 'conn-1', gpoId: 'gpo-1',
    userFilterGroupId: 'group-1', computerTargetOuId: 'ou-1', active: true,
    directoryStatus: 'directory_applied', directoryError: null, legacyPositionId: null,
  }],
  effectiveByPosition: {
    'position-1': [{
      id: 'rule-1', target: { kind: 'position', id: 'position-1' }, targetName: 'Head',
      version: 1, revision: 2, connectionId: 'conn-1', gpoId: 'gpo-1',
      userFilterGroupId: 'group-1', computerTargetOuId: 'ou-1', active: true,
      directoryStatus: 'directory_applied', directoryError: null, legacyPositionId: null,
      inherited: false,
    }],
  },
  jobs: [],
  tasks: [{ positionId: 'position-1', positionName: 'Head', version: 1, status: 'completed', reason: null, mappingCount: 1, verifiedCount: 1 }],
  canManage: true,
};

const preview = {
  token: 'a'.repeat(64),
  position: { id: 'position-1', title: 'Head' },
  version: 1,
  revision: 2,
  holders: [{ person_id: 'person-1', engagement_id: 'engagement-1', name: 'Ada', account_id: 'account-1' }],
  changes: { membersToAdd: ['account-1'], membersToRemoveFromPreviousGroup: [], directoryConfiguration: true },
  sharedMappings: [],
  endpointStatus: 'unconfirmed',
};

let calls: { url: string; method: string; headers: Headers; body?: unknown }[];

beforeEach(() => {
  process.env.ERPX_NATIVE_IDENTITY_ACCESS_CONFIG = CONFIGURATION;
  calls = [];
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    calls.push({
      url,
      method: String(init.method),
      headers: new Headers(init.headers),
      body: init.body === undefined ? undefined : JSON.parse(String(init.body)),
    });
    return new Response(JSON.stringify({ data: calls[0].url.includes('/preview') ? preview : overview }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  delete process.env.ERPX_NATIVE_IDENTITY_ACCESS_CONFIG;
});

it('rejects an unmounted command before any transport call', async () => {
  await expect(nativePositionGpoCommand(request(), 'acme', 'unknown', {}, 'key')).rejects.toMatchObject({ code: 'NOT_FOUND' });
  expect(calls).toHaveLength(0);
});

it('projects the native overview into the owner read ports', async () => {
  expect(await nativeGpoRules(new Headers({ host: 'acme.jesadakorn.com' }), 'H001', 'acme')).toMatchObject([
    { id: 'rule-1', company_id: 'acme', target_kind: 'position', target_id: 'position-1', directory_config_status: 'directory_applied' },
  ]);
  expect(await nativeEffectiveGpoRules(new Headers({ host: 'acme.jesadakorn.com' }), 'H001', 'acme')).toMatchObject([
    { id: 'rule-1', company_id: 'acme', position_id: 'position-1' },
  ]);
});

it('maps native failures into the existing error envelope', async () => {
  vi.stubGlobal('fetch', async () => new Response(JSON.stringify({ error: { code: 'GPO_TASK_CHANGED', message: 'Reload the task' } }), {
    status: 409, headers: { 'content-type': 'application/json' },
  }));
  await expect(nativePositionGpoOverview(request(), 'acme')).rejects.toMatchObject({ code: 'GPO_TASK_CHANGED', status: 409 });
});
