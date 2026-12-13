import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

const { nativeRequest, requireWorkContext, holdingResources } = vi.hoisted(() => ({
  nativeRequest: vi.fn(), requireWorkContext: vi.fn(), holdingResources: vi.fn(),
}));
vi.mock('server-only', () => ({}));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
vi.mock('@erpx/identity-access-server/public/authorization', () => ({ requireWorkContext }));
vi.mock('@erpx/platform-runtime-server/public/runtime', () => ({ holdingResources }));

const incoming = { headers: new Headers(), cookie: '' };
vi.mock('next/headers', () => ({
  headers: async () => incoming.headers,
  cookies: async () => ({ toString: () => incoming.cookie }),
}));

import {
  nativeInboxAvailable,
  nativeInboxNotificationsSSR,
  nativeInboxSummarySSR,
} from '../../../modules/collaboration/server/src/public/native-inbox-page';

const root = resolve(process.cwd());
const screen = readFileSync(
  resolve(root, 'platform/workplace/src/routes/holdings/[holdingSlug]/inbox/notifications/_screen.tsx'), 'utf8',
);
const presenter = readFileSync(
  resolve(root, 'modules/collaboration/server/src/adapters/notification-presentation.ts'), 'utf8',
);
const barrel = readFileSync(
  resolve(root, 'modules/collaboration/server/src/public/notification-presentation.ts'), 'utf8',
);
const client = readFileSync(
  resolve(root, 'modules/collaboration/server/src/public/native-inbox-page.ts'), 'utf8',
);

const ENV = 'ERPX_NATIVE_COLLABORATION_CONFIG';
const original = process.env[ENV];
const config = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3196', timeoutMs: 1000 });
const actor = {
  holdingId: 'h001', holdingSlug: 'acme', companyId: 'selected-company', assignmentId: 'selected-assignment',
  authority: { revision: 7, assignmentVersion: 3 },
  scope: { kind: 'department', branchSlug: 'main', departmentSlug: 'ops' },
} as WorkContext;
const selectedHeaders = {
  accept: 'application/json', host: 'acme.example.test', cookie: '__Host-erpx-product=session',
  'x-erpx-context-company': 'selected-company', 'x-erpx-context-assignment': 'selected-assignment',
  'x-erpx-context-revision': '7', 'x-erpx-context-assignment-version': '3',
  'x-erpx-workspace-branch': 'main', 'x-erpx-workspace-department': 'ops',
};
const item = {
  id: 'delivery-1', eventId: 'event-1', message: 'POS source update', createdAt: 5,
  sourceType: 'collaboration_post', sourceId: 'post-1', category: 'work',
  href: null, readAt: null, archivedAt: null,
};
const page = { items: [item], nextCursor: null, hasMore: false };
const summary = { unread: 1, categories: { work: 1 } };
const ok = (data: unknown) => new Response(JSON.stringify({ data }), {
  status: 200, headers: { 'content-type': 'application/json' },
});

beforeEach(() => {
  process.env[ENV] = config;
  vi.resetAllMocks();
  incoming.headers = new Headers({
    host: 'acme.example.test', 'x-erpx-context-company': 'forged-company',
    'x-erpx-context-assignment': 'forged-assignment',
  });
  incoming.cookie = '__Host-erpx-product=session';
});
afterEach(() => {
  if (original === undefined) delete process.env[ENV];
  else process.env[ENV] = original;
  vi.unstubAllGlobals();
});

describe('workplace inbox screen native-only cut', () => {
  it('screen has no availability gate and no TS read fallback', () => {
    expect(screen).toContain('const data=await notificationWorkspace(actor,productHost)');
    expect(screen).not.toContain('nativeInboxAvailable');
    expect(screen).not.toContain('notificationWorkspace(actor,productHost):');
    expect(screen).not.toContain('notificationWorkspace(actor,productHost) :');
    expect(screen).not.toContain('inboxPage');
    expect(screen).not.toContain('inboxSummary');
    expect(screen).not.toContain('nativeInboxNotificationsSSR');
    expect(screen).not.toContain('nativeInboxSummarySSR');
  });

  it('presenter serves the native page and summary and deleted the TS SQL reads', () => {
    expect(presenter).toContain('nativeInboxNotificationsSSR(actor,"?view=unread")');
    expect(presenter).toContain('nativeInboxSummarySSR(actor)');
    expect(presenter).not.toContain('inboxPage(');
    expect(presenter).not.toContain('inboxSummary(');
    // Purchase-facts gate parity stays owner-side; only the inbox reads moved.
    expect(presenter).toContain('readCompanyPurchaseFacts(write,actor.companyId)');
    expect(presenter).toContain('"work.today","history"');
  });

  it('keeps the presenter export for SSR/test callers', () => {
    expect(barrel).toContain('export {notificationWorkspace}');
    expect(client).toContain('export async function nativeInboxNotificationsSSR');
    expect(client).toContain('export async function nativeInboxSummarySSR');
  });

  it('retirement:ts-statements: TS inbox-screen fallback reads fall 3 -> 0', () => {
    const count = (text: string, re: RegExp) => (text.match(re) ?? []).length;
    // BEFORE: 1 screen fallback behind nativeInboxAvailable() + 2 presenter
    // SQL reads (inboxPage, inboxSummary). AFTER: neither remains.
    const before = 3;
    const after = count(screen, /nativeInboxAvailable\(\)/g)
      + count(presenter, /inboxPage\(write,actor|inboxSummary\(write,actor/g);
    expect(count(screen, /notificationWorkspace\(actor,productHost\)/g)).toBe(1);
    expect(after).toBe(0);
    expect(after).toBeLessThan(before);
  });
});

describe('native inbox SSR transport', () => {
  it('reports availability from transport configuration', () => {
    expect(nativeInboxAvailable()).toBe(true);
    delete process.env[ENV];
    expect(nativeInboxAvailable()).toBe(false);
  });

  it('forwards the exact Holding Host, cookie and resolved scope on the unread page', async () => {
    nativeRequest.mockResolvedValue(ok(page));
    expect(await nativeInboxNotificationsSSR(actor, '?view=unread')).toEqual(page);
    expect(nativeRequest).toHaveBeenCalledOnce();
    const [url, init, timeout] = nativeRequest.mock.calls[0]!;
    expect(url.href).toBe('http://127.0.0.1:3196/api/v1/holdings/acme/inbox/notifications?view=unread');
    expect(init).toEqual({ method: 'GET', headers: selectedHeaders });
    expect(timeout).toBe(1000);
  });

  it('validates the summary payload and fails closed on malformed data', async () => {
    nativeRequest.mockResolvedValueOnce(ok(summary)).mockResolvedValueOnce(ok({ unread: '1', categories: {} }));
    expect(await nativeInboxSummarySSR(actor)).toEqual(summary);
    await expect(nativeInboxSummarySSR(actor)).rejects.toMatchObject({ code: 'NATIVE_COLLABORATION_FAILED', status: 503 });
  });

  it('fails closed when native transport is not configured', async () => {
    delete process.env[ENV];
    await expect(nativeInboxSummarySSR(actor)).rejects.toMatchObject({
      code: 'NATIVE_COLLABORATION_UNAVAILABLE', status: 503,
    });
  });
});

describe('inbox GET arms gateway-owned (route gone)', () => {
  const route = readFileSync(
    resolve(root, 'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/inbox/[[...path]]/route.ts'), 'utf8',
  );
  const http = readFileSync(
    resolve(root, 'modules/collaboration/server/src/adapters/inbox_http.rs'), 'utf8',
  );
  const postHttp = readFileSync(
    resolve(root, 'modules/collaboration/server/src/adapters/inbox_post_http.rs'), 'utf8',
  );
  const gateway = readFileSync(resolve(root, 'scripts/local/native-api-paths.json'), 'utf8');

  it('deletes the GET export and native GET dispatch; POST notices arm deleted, catch-all shell stays', () => {
    expect(route).not.toContain('export async function GET');
    expect(route).not.toContain('nativeInboxNotices');
    expect(route).not.toContain('nativeInboxNotice');
    expect(route).not.toContain('nativeInboxSummary');
    expect(route).not.toContain('nativeInboxNotifications');
    expect(route).not.toContain('nativeInboxPeople');
    // POST notices -> sendNotice deleted (OCW618): gateway pin owns it natively.
    expect(route).not.toContain('sendNotice');
    expect(route).not.toContain('path[0]==="notices"');
    expect(route).toContain('export async function POST');
    expect(route).toContain('"INBOX_RESOURCE_NOT_FOUND"');
  });

  it('pins all five GETs and both POSTs to the mounted Rust inbox routers', () => {
    for (const path of ['"inbox/summary"', '"inbox/notifications"', '"inbox/people"', '"inbox/notices"', '"inbox/notices/{id}"', '"inbox/notifications/{id}/state"']) {
      expect(gateway).toContain(path);
    }
    expect(postHttp).toContain('"/api/v1/holdings/{holding_slug}/inbox/notices"');
    expect(postHttp).toContain('"/api/v1/holdings/{holding_slug}/inbox/notifications/{notification_id}/state"');
    expect(postHttp).toContain('post(send_notice)');
    for (const path of [
      '"/api/v1/holdings/{holding_slug}/inbox/summary"',
      '"/api/v1/holdings/{holding_slug}/inbox/notifications"',
      '"/api/v1/holdings/{holding_slug}/inbox/people"',
      '"/api/v1/holdings/{holding_slug}/inbox/notices"',
      '"/api/v1/holdings/{holding_slug}/inbox/notices/{notice_id}"',
    ]) {
      expect(http).toContain(path);
    }
  });
});
