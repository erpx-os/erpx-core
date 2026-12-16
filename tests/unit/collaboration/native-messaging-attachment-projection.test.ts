import { nativeMessagingFileContent, nativeMessagingHistory, nativeMessagingWorkspaceSSR } from '@erpx/collaboration-server/public/native-messaging-page';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');

describe('Private Messaging attachment reader retirement', () => {
  it('removes both TypeScript entrypoints, package exports and plan-only kinds', () => {
    for (const directory of ['adapters', 'public'])
      expect(existsSync(resolve(root, directory, 'messaging-attachment-read.ts'))).toBe(false);

    const exports = JSON.parse(readFileSync(resolve(root, '../package.json'), 'utf8')).exports;
    expect(exports).not.toHaveProperty('./adapters/messaging-attachment-read');
    expect(exports).not.toHaveProperty('./public/messaging-attachment-read');
    const planner = readFileSync(resolve(root, 'adapters/notification_statement.rs'), 'utf8');
    expect(planner).not.toContain('"messaging_attachment_image_head" =>');
    expect(planner).not.toContain('"messaging_attachment_files" =>');
  });
});

describe('retirement:ts-statements', () => {
  it('keeps attachment reads below the retirement ceiling', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThanOrEqual(210);
  });
});

const { headers, cookies, nativeRequest, requireWorkContext, holdingResources } = vi.hoisted(() => ({
  headers: vi.fn(),
  cookies: vi.fn(),
  nativeRequest: vi.fn(),
  requireWorkContext: vi.fn(),
  holdingResources: vi.fn(),
}));
vi.mock('server-only', () => ({}));
vi.mock('next/headers', () => ({ headers, cookies }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));

vi.mock('@erpx/identity-access-server/public/authorization', () => ({ requireWorkContext }));
vi.mock('@erpx/platform-runtime-server/public/runtime', () => ({ holdingResources }));

const actor = {
  holdingSlug: 'acme',
  companyId: 'company-1',
  assignmentId: 'selected-assignment',
  authority: { revision: 14, assignmentVersion: 20 },
  scope: { kind: 'department', branchSlug: 'main', departmentSlug: 'support' },
} as WorkContext;

it('downloads bytes through the registered Host and resolved selection', async () => {
  vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG', JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:41705', timeoutMs: 1200,
  }));
  const headers = {
    host: 'acme.example.test', cookie: 'session=explicit',
    'x-erpx-context-company': 'untrusted',
    'x-erpx-context-assignment': 'untrusted',
    'x-erpx-context-revision': '3',
    'x-erpx-workspace-branch': 'untrusted',
  };
  nativeRequest.mockResolvedValueOnce(new Response('file bytes', {
    headers: {
      'content-type': 'image/webp',
      'content-security-policy': "default-src 'none'",
      'set-cookie': 'unexpected=1',
    },
  }));
  try {
    const response = await nativeMessagingFileContent(
      new Request('https://acme.example.test/api/files', { headers }),
      actor, 'file/one', 'preview',
    );
    expect(nativeRequest).toHaveBeenLastCalledWith(
      new URL('http://127.0.0.1:41705/api/v1/holdings/acme/messaging/files/file%2Fone?variant=preview'),
      { method: 'GET', headers: {
        host: 'acme.example.test', cookie: 'session=explicit',
        'x-erpx-context-company': 'company-1',
        'x-erpx-context-assignment': 'selected-assignment',
        'x-erpx-context-revision': '14',
        'x-erpx-context-assignment-version': '20',
        'x-erpx-workspace-branch': 'main',
        'x-erpx-workspace-department': 'support',
      } },
      1200,
    );
    expect(await response.text()).toBe('file bytes');
    expect(response.headers.get('content-security-policy')).toBe("default-src 'none'");
    expect(response.headers.get('set-cookie')).toBeNull();
  } finally {
    vi.unstubAllEnvs();
  }
});
const room = {
  id: 'r-1', name: 'Sales', kind: 'channel', organizationNodeId: 'node',
  teamId: 't-1', ownerId: 'manager', private: false, version: 2,
  lastSeq: 1, unread: 0, preview: 'Hello', updatedAt: 10,
};
const overview = {
  rooms: [room],
  teams: [{ id: 't-1', name: 'Business', ownerId: 'manager', organizationManaged: true, version: 1 }],
  purchase: { newWork: false, settleExisting: true, history: true, revision: 'r9' },
};
const history = {
  room,
  messages: [{
    id: 'm1', seq: 1, senderId: 'manager', senderName: 'Manager',
    body: 'Hello', createdAt: 10,
    files: [{ id: 'f1', name: 'evidence.txt', type: 'text/plain', bytes: 10 }],
  }],
  hasMore: false,
};

describe('Messaging SSR native transport', () => {
  afterEach(() => vi.unstubAllEnvs());
  beforeEach(() => {
    vi.resetAllMocks();
    vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG', JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:41705', timeoutMs: 1200,
    }));
    headers.mockResolvedValue(new Headers({
      host: 'acme.example.test',
      'x-erpx-context-assignment': 'untrusted-assignment',
      'x-erpx-workspace-branch': 'untrusted-branch',
    }));
    cookies.mockResolvedValue({ toString: () => '__Host-erpx-product=session' });
  });

  it('captures one selected scope for the Overview and visible History and maps the native DTO', async () => {
    nativeRequest.mockResolvedValueOnce(Response.json({ data: overview }));
    nativeRequest.mockResolvedValueOnce(Response.json({ data: history }));
    const result = await nativeMessagingWorkspaceSSR(actor, 'r-1');
    const forwarded = {
      accept: 'application/json', host: 'acme.example.test', cookie: '__Host-erpx-product=session',
      'x-erpx-context-company': 'company-1', 'x-erpx-context-assignment': 'selected-assignment',
      'x-erpx-context-revision': '14', 'x-erpx-context-assignment-version': '20',
      'x-erpx-workspace-branch': 'main', 'x-erpx-workspace-department': 'support',
    };
    expect(nativeRequest.mock.calls.map(([url, init, timeout]) => [url.pathname, init, timeout])).toEqual([
      ['/api/v1/holdings/acme/messaging', { method: 'GET', headers: forwarded }, 1200],
      ['/api/v1/holdings/acme/messaging/rooms/r-1/messages', { method: 'GET', headers: forwarded }, 1200],
    ]);
    expect(result.overview).toMatchObject({
      rooms: [{ organization_node_id: 'node', owner_id: 'manager', team_id: 't-1' }],
      teams: [{ organization_managed: true, owner_id: 'manager' }],
      purchase: overview.purchase,
    });
    expect(result.history?.messages[0]).toMatchObject({
      sender_id: 'manager', sender_name: 'Manager', created_at: 10,
      files: [{ original_name: 'evidence.txt', media_type: 'text/plain' }],
    });
  });

  it('normalizes browser History cursors and binds them to the resolved assignment', async () => {
    nativeRequest.mockImplementation(async () => Response.json({ data: history }));
    const request = new Request('https://acme.example.test/messaging', {
      headers: {
        host: 'acme.example.test',
        cookie: '__Host-erpx-product=session',
        'x-erpx-context-company': 'forged-company',
        'x-erpx-context-assignment-version': '999',
        'x-erpx-workspace-department': 'forged-department',
      },
    });
    expect(await nativeMessagingHistory(request, actor, 'r-1', 12)).toMatchObject({
      room: { id: 'r-1' },
      messages: [{ sender_id: 'manager', files: [{ original_name: 'evidence.txt', media_type: 'text/plain' }] }],
      hasMore: false,
    });
    await nativeMessagingHistory(request, actor, 'r-1', undefined, 0);
    expect(nativeRequest.mock.calls.map(([url]) => url.search)).toEqual(['?before=12', '?after=0']);
    expect(nativeRequest.mock.calls[0][1].headers).toMatchObject({
      'x-erpx-context-company': 'company-1',
      'x-erpx-context-assignment-version': '20',
      'x-erpx-workspace-department': 'support',
    });
  });

  it('returns a service error when browser History has no native transport', async () => {
    vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG', undefined);
    const request = new Request('https://acme.example.test/messaging', {
      headers: { host: 'acme.example.test' },
    });
    await expect(nativeMessagingHistory(request, actor, 'r-1'))
      .rejects.toMatchObject({ status: 503, code: 'NATIVE_COLLABORATION_UNAVAILABLE' });
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it('skips History when the Overview cannot see the room', async () => {
    nativeRequest.mockResolvedValueOnce(Response.json({ data: { ...overview, rooms: [] } }));
    expect((await nativeMessagingWorkspaceSSR(actor, 'other-room')).history).toBeUndefined();
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it('fails closed on unconfigured, unselected or malformed reads', async () => {
    vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG', undefined);
    await expect(nativeMessagingWorkspaceSSR(actor)).rejects.toMatchObject({ status: 503 });
    await expect(nativeMessagingWorkspaceSSR({ ...actor, authority: undefined }))
      .rejects.toMatchObject({ status: 409, code: 'WORK_CONTEXT_CHANGED' });
    expect(nativeRequest).not.toHaveBeenCalled();
    vi.stubEnv('ERPX_NATIVE_COLLABORATION_CONFIG', JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:41705', timeoutMs: 1200,
    }));
    nativeRequest.mockResolvedValueOnce(Response.json({ data: { rooms: [null], teams: [] } }));
    await expect(nativeMessagingWorkspaceSSR(actor))
      .rejects.toMatchObject({ status: 503, code: 'NATIVE_COLLABORATION_FAILED' });
  });
});

describe('retirement:product-messaging-route', () => {
  it('removes the product route and export; Rust router and gateway serve every former subpath', () => {
    const repo = process.cwd();
    const route = 'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/messaging/[[...path]]/route.ts';
    expect(existsSync(resolve(repo, route)), route).toBe(false);
    const products = JSON.parse(readFileSync(resolve(repo, 'products/apps/ui/package.json'), 'utf8'));
    expect(products.exports).not.toHaveProperty('./routes/api/v1/holdings/[holdingSlug]/messaging/[[...path]]/route');
    const http = readFileSync(resolve(repo, 'modules/collaboration/server/src/adapters/messaging_http.rs'), 'utf8');
    expect(http).toContain('pub fn messaging_router');
    for (const path of [
      '"/api/v1/holdings/{holding_slug}/messaging"',
      '"/api/v1/holdings/{holding_slug}/messaging/files/{file_id}"',
      '"/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}/messages"',
      '"/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}/members"',
      '"/api/v1/holdings/{holding_slug}/messaging/teams/{team_id}/members"',
      '"/api/v1/holdings/{holding_slug}/messaging/teams"',
      '"/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}/files/{file_id}"',
      '"/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}"',
      '"/api/v1/holdings/{holding_slug}/messaging/teams/{team_id}"',
    ]) expect(http).toContain(path);
    for (const handler of [
      'get(read_overview)', 'get(read_file)', 'get(read_history).post(send_message)',
      'get(read_room_members)', 'get(read_team_members)', 'post(create_team)',
      'put(upload_file)', 'post(manage_room)', 'post(manage_team)',
    ]) expect(http).toContain(handler);
    const gateway = JSON.parse(readFileSync(resolve(repo, 'scripts/local/native-api-paths.json'), 'utf8'));
    const templated = new Set(gateway.holdingPaths.map((x: { method: string; path: string }) => `${x.method} ${x.path}`));
    for (const entry of [
      'GET messaging', 'GET messaging/files/{id}', 'GET messaging/rooms/{id}/messages',
      'POST messaging/rooms/{id}/messages', 'GET messaging/rooms/{id}/members',
      'GET messaging/teams/{id}/members', 'POST messaging/teams', 'POST messaging/rooms/{id}',
      'POST messaging/teams/{id}', 'PUT messaging/rooms/{roomId}/files/{fileId}',
    ]) expect(templated.has(entry), entry).toBe(true);
    const mount = readFileSync(resolve(repo, 'platform/composition/src/private_development_api.rs'), 'utf8');
    expect(mount).toContain('messaging_router(');
    expect(mount).toContain('messaging_targets');
  });
});
