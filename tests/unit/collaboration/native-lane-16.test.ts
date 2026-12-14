import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
vi.mock('server-only', () => ({}));
const incoming = { value: { host: 'acme.jesadakorn.com', company: 'company-1' } as { host: string | null; company: string | null } };
vi.mock('next/headers', () => ({
  headers: async () => new Headers({
    ...(incoming.value.host === null ? {} : { host: incoming.value.host }),
    ...(incoming.value.company === null ? {} : { 'x-erpx-context-company': incoming.value.company }),
  }),
}));
import {
  taskSocialOrigin,
  type Lane16Actor,
} from '../../../modules/collaboration/server/src/adapters/native-lane-16/client';

const ENV = 'ERPX_NATIVE_LANE_16_READ_CONFIG';
const original = process.env[ENV];
const holdings = [
  { origin: 'https://acme.jesadakorn.com', host: 'acme.jesadakorn.com', holdingId: 'h001', holdingSlug: 'acme' },
  { origin: 'https://northstar.jesadakorn.com', host: 'northstar.jesadakorn.com', holdingId: 'h002', holdingSlug: 'northstar' },
  { origin: 'https://erpx-internal.jesadakorn.com', host: 'erpx-internal.jesadakorn.com', holdingId: 'h003', holdingSlug: 'erpx' },
];
const config = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 10000, holdings });
const db = {} as never;
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const ok = (data: unknown) => new Response(JSON.stringify({ data }), {
  status: 200, headers: { 'content-type': 'application/json' },
});
const transport = (data: unknown) =>
  vi.fn(async () => ok(data));
const actor: Lane16Actor = { holdingId: 'h001', holdingSlug: 'acme', companyId: 'company-1' };

beforeEach(() => {
  process.env[ENV] = config;
  incoming.value = { host: 'acme.jesadakorn.com', company: 'company-1' };
});
afterEach(() => {
  if (original === undefined) delete process.env[ENV];
  else process.env[ENV] = original;
  vi.unstubAllGlobals();
});

describe('native Collaboration lane 16 retained task facts', () => {
  it('transports the task-origin projection on the exact registered route', async () => {
    const calls: { url: URL; headers: Record<string, string>; body: Record<string, unknown> }[] = [];
    const fn = vi.fn(async (url: URL, headers: Record<string, string>, raw: string) => {
      calls.push({ url, headers, body: JSON.parse(raw) as Record<string, unknown> });
      return ok({ kind: 'task-origin', row: { post_id: 'post-1' } });
    });

    expect(await taskSocialOrigin(db, 'task-1', actor, fn)).toEqual({ post_id: 'post-1' });
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url.toString()).toBe(
      'http://127.0.0.1:3198/api/v1/holdings/acme/collaboration/native-lane-16/sent-notices',
    );
    expect(calls[0]!.body).toEqual({ kind: 'task-origin', taskId: 'task-1' });
    expect(calls[0]!.headers).toMatchObject({
      host: 'acme.jesadakorn.com', origin: 'https://acme.jesadakorn.com',
      'x-erpx-context-company': 'company-1', 'x-erpx-context-holding': 'h001',
    });
    expect(calls[0]!.headers['x-erpx-context-user']).toBeUndefined();
    expect(process.env[ENV]).toBeDefined();
  });

  it('selects every registered Holding by WorkContext, never the first one', async () => {
    const seen: URL[] = [];
    const fn = vi.fn(async (url: URL) => {
      seen.push(url);
      return ok({ kind: 'task-origin', row: null });
    });
    incoming.value = { host: 'northstar.jesadakorn.com', company: 'company-2' };
    await taskSocialOrigin(db, 'task-1', { holdingId: 'h002', holdingSlug: 'northstar', companyId: 'company-2' }, fn);
    expect(seen[0]!.toString()).toContain('/holdings/northstar/');

    incoming.value = { host: 'erpx-internal.jesadakorn.com', company: 'company-3' };
    await taskSocialOrigin(db, 'task-1', { holdingId: 'h003', holdingSlug: 'erpx', companyId: 'company-3' }, fn);
    expect(seen[1]!.toString()).toContain('/holdings/erpx/');

    // Legacy caller without a WorkContext is pinned by the exact incoming Host.
    incoming.value = { host: 'acme.jesadakorn.com', company: 'company-1' };
    await taskSocialOrigin(db, 'task-1', undefined, fn);
    expect(seen[2]!.toString()).toContain('/holdings/acme/');
  });

  it('fails closed on unknown WorkContext, unknown Host and malformed config', async () => {
    await expect(taskSocialOrigin(db, 'task-1', { holdingId: 'h009', holdingSlug: 'ghost', companyId: 'company-9' }, transport([])))
      .rejects.toMatchObject({ status: 409, code: 'LANE_16_WORK_CONTEXT_CHANGED' });
    incoming.value = { host: 'evil.example.test', company: 'company-1' };
    await expect(taskSocialOrigin(db, 'task-1', undefined, transport([])))
      .rejects.toMatchObject({ status: 409, code: 'LANE_16_WORK_CONTEXT_CHANGED' });
    incoming.value = { host: 'acme.jesadakorn.com', company: 'company-1' };
    for (const bad of [
      JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 10000, holdings: [] }),
      JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 10000, holdings: Array.from({ length: 65 }, (_, i) => ({ ...holdings[0]!, holdingId: `h${i}` })) }),
      JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 10000, holdings: [{ ...holdings[0]!, host: 'wrong.example.test' }] }),
    ]) {
      process.env[ENV] = bad;
      await expect(taskSocialOrigin(db, 'task-1', actor, transport([])))
        .rejects.toMatchObject({ status: 503 });
    }
  });

  // Push registration reads migrated to the Rust surface (web-push TS
  // deletion): the TS lane-16 client bridge (pushPreferences,
  // pushSessionSubscriptionCount, pushEndpointOwner) is deleted, and the
  // strict request/response shapes are owned by native_lane_16/http.rs +
  // application.rs tests. The SQL byte oracles are pinned in the next test.

  it('pins the SQL and result oracles shared with the Rust lane', () => {
    const src = readFileSync(
      'modules/collaboration/server/src/adapters/native_lane_16/postgres.rs', 'utf8',
    );
    const needle = (name: string) => {
      const match = src.match(new RegExp(`pub const ${name}: &str = r#"([\\s\\S]*?)"#;`))
        ?? src.match(new RegExp(`pub const ${name}: &str =\\s*"([^"]+)"`));
      expect(match).not.toBeNull();
      return match![1]!.replace(/\\n/g, '\n');
    };
    expect(sha(needle('SQL_TASK_ORIGIN'))).toBe('908c925016c228ff04f3934739a7da0877bccda710e3107bc8588642034d6f14');
    // Migrated push-read oracles: the deleted TS client bridge tests pinned
    // these shapes; the Rust constants keep the retired literals byte-exact.
    expect(needle('SQL_PUSH_PREFERENCES')).toBe('SELECT * FROM push_preferences WHERE company_id=? AND user_id=?');
    expect(needle('SQL_PUSH_SESSION_COUNT')).toBe('SELECT count(*)::int n FROM push_subscriptions WHERE company_id=? AND user_id=? AND session_id=?');
    expect(needle('SQL_PUSH_ENDPOINT_OWNER')).toBe('SELECT id,user_id,session_id FROM push_subscriptions WHERE company_id=? AND endpoint_hash=?');
    const http = readFileSync(
      'modules/collaboration/server/src/adapters/native_lane_16/http.rs', 'utf8',
    );
    expect(http.match(/#\[serde\(rename_all = "camelCase", deny_unknown_fields\)\]/g)).toHaveLength(3);
    for (const field of [
      'company_id', 'task_id',
      'user_id', 'session_id', 'endpoint_hash',
    ]) expect(http).toContain(field);
  });

  it('emits no SQL from the replaced TypeScript adapter or the client', () => {
    for (const path of [
      'modules/collaboration/server/src/adapters/people-app-entrypoint-facts.ts',
      'modules/collaboration/server/src/adapters/native-lane-16/client.ts',
    ]) {
      const source = readFileSync(path, 'utf8');
      expect(source).not.toMatch(/SELECT\s|INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|pg_advisory/i);
    }
    const facts = readFileSync('modules/collaboration/server/src/public/people-app-entrypoint-facts.ts', 'utf8');
    const client = readFileSync('modules/collaboration/server/src/adapters/native-lane-16/client.ts', 'utf8');
    for (const legacy of ['sentNoticeRows', 'sentNoticeRow', 'sentNoticeDeliveryCount']) {
      expect(facts).not.toContain(legacy);
      expect(client).not.toContain(legacy);
    }
    // The TS web-push adapter is deleted; its SQL literals live only in the
    // Rust lane-16 constants pinned above.
    expect(existsSync('modules/collaboration/server/src/adapters/web-push.ts')).toBe(false);
  });

  it('fails closed on missing config, 5xx and malformed payloads', async () => {
    delete process.env[ENV];
    await expect(taskSocialOrigin(db, 'task-1', actor))
      .rejects.toMatchObject({ status: 503, code: 'LANE_16_READ_CONFIGURATION_REQUIRED' });

    process.env[ENV] = config;
    vi.stubGlobal('fetch', vi.fn(async () => new Response('down', { status: 503 })));
    await expect(taskSocialOrigin(db, 'task-1', actor))
      .rejects.toMatchObject({ status: 503, code: 'LANE_16_NATIVE_READ_UNAVAILABLE' });

    for (const payload of [
      {},
      { data: { kind: 'task-origin', row: { post_id: 'post-1', injected: 'SELECT 1' } } },
    ]) {
      await expect(taskSocialOrigin(db, 'task-1', actor, transport(payload)))
        .rejects.toMatchObject({ status: 503, code: 'LANE_16_NATIVE_READ_RESPONSE_INVALID' });
    }
  });

  it('records the final owner SELECT KPI after lanes 15 and 16', () => {
    const root = 'modules/collaboration/server/src';
    const files = readdirSync(root, { recursive: true }).filter((name): name is string =>
      typeof name === 'string' && name.endsWith('.ts'));
    let count = 0;
    for (const file of files) {
      count += (readFileSync(`${root}/${file}`, 'utf8').match(/SELECT /g) ?? []).length;
    }
    expect(count).toBe(0);
  });
});
