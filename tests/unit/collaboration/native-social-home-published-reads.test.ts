import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
vi.mock('server-only', () => ({}));
// FU-C3 collaboration cutover: live scopes now plan predicates through the
// async native client; answer it with the frozen sync builder so this
// suite keeps asserting byte-identical composition (r72 precedent).
vi.mock('@erpx/commercial-server/adapters/native-owner-read', async () => {
  const builder = await import('@erpx/commercial-server/adapters/purchased-capability-sql');
  return {
    nativeCommercialCapabilityPredicate: async (company: string, capability: string, purpose: Parameters<typeof builder.purchasedCapabilityPredicate>[2], now: string) =>
      builder.purchasedCapabilityPredicate(company, capability, purpose, now),
  };
});
vi.mock('@erpx/operations-server/public/native-operations-read', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@erpx/operations-server/public/native-operations-read')>();
  const { readFileSync } = await import('node:fs');
  const { resolve } = await import('node:path');
  const text = readFileSync(resolve(process.cwd(), 'modules/operations/server/src/adapters/native_operations_read_sql.rs'), 'utf8');
  const sqlFor = (kind: string): string => {
    const name = new RegExp(`pub const (\\w+): &str =\\s*"${kind}";`).exec(text)?.[1];
    if (!name) throw new Error(`MISSING_KIND:${kind}`);
    for (const cand of [...new Set([`SQL_${name}`, `SQL_${name.replace(/^(RD_|PC_)/, '')}`])]) {
      const raw = new RegExp(`const ${cand}: &str = r#"(.*?)"#;`, 's').exec(text);
      if (raw) return raw[1];
      const esc = new RegExp(`const ${cand}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`).exec(text);
      if (esc) return JSON.parse(esc[1]) as string;
    }
    throw new Error(`MISSING_SQL:${kind}`);
  };
  return { ...actual, nativeOperationsReadSql: async (kind: string) => ({ sql: sqlFor(kind), values: [] }) };
});
import { postRevisionHistory } from '../../../modules/collaboration/server/src/adapters/social-home';
import { setNativeProjectReadTransportForTest } from '../../../modules/projects/server/src/adapters/native-projects-read';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
// Lane 149 retired readablePostHead; the local literal is the exact retired
// rendering, pinned against the native planner bytes in the test below.
const readablePostHead = (cols: string, tail: string) => `SELECT p.${cols} FROM social_posts p WHERE p.id=? AND p.company_id=? AND ${tail}`;
import { sourceAccessSql } from '../../../modules/collaboration/server/src/public/social-source-policy';
import { workSocialReadScope } from '../../../modules/collaboration/server/src/public/work-social-read-policy';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, 'adapters', f), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

const rustTexts = new Map<string, string>();
function rustSql(file: string, kind: string): string {
  let text = rustTexts.get(file);
  if (!text) { text = readFileSync(resolve(process.cwd(), file), 'utf8'); rustTexts.set(file, text); }
  const name = new RegExp(`pub const (\\w+): &str =\\s*"${kind}";`).exec(text)?.[1];
  if (!name) throw new Error(`MISSING_KIND:${kind}`);
  for (const cand of [...new Set([`SQL_${name}`, `SQL_${name.replace(/^(RD_|PC_)/, '')}`])]) {
    const raw = new RegExp(`const ${cand}: &str = r#"(.*?)"#;`, 's').exec(text);
    if (raw) return raw[1];
    const esc = new RegExp(`const ${cand}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`).exec(text);
    if (esc) return JSON.parse(esc[1]) as string;
  }
  throw new Error(`MISSING_SQL:${kind}`);
}

let plannerTextCache: string | undefined;
function fragmentSql(kind: string): string {
  if (!plannerTextCache) plannerTextCache = src('notification_statement.rs');
  const simple = new RegExp(`"${kind}" => ("(?:[^"\\\\]|\\\\.)*"),`).exec(plannerTextCache);
  if (simple) return JSON.parse(simple[1]) as string;
  const block = new RegExp(`"${kind}" => \\{\\s*("(?:[^"\\\\]|\\\\.)*")\\s*\\}`).exec(plannerTextCache);
  if (block) return JSON.parse(block[1]) as string;
  throw new Error(`MISSING_FRAGMENT:${kind}`);
}

function installSeams() {
  setIdentityControlReadForTest(async (kind) => ({ sql: rustSql('modules/identity-access/server/src/adapters/control_read_plan.rs', kind), values: [] }));
  setNativeProjectReadTransportForTest(async (_url, init) => {
    const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
    return new Response(JSON.stringify({ data: { statements: [{ sql: rustSql('modules/projects/server/src/adapters/native_read_sql.rs', body.kind), values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
  });
}

function fakeDb() {
  const calls: { sql?: string; binds?: unknown[]; sqls: string[] } = { sqls: [] };
  const db = {
    prepare(sql: string) {
      calls.sql = sql;
      calls.sqls.push(sql);
      return {
        bind(...values: unknown[]) {
          if (sql.includes('p.author_id')) calls.binds = values;
          return {
            async first() { return sql.includes('p.author_id') ? { author_id: 'user-1' } : null; },
            async all() { return { results: [] }; },
          };
        },
      };
    },
  } as unknown as SqlDatabase;
  return { db, calls };
}

type Body = { kind?: string; valuesJson?: string; ctePrefix?: string; runtimePredicate?: string; companyId?: string };

function stubPlanner(bodies: Body[], scope: () => { prefix: string; where: string } = () => { throw new Error('ENFORCED_SCOPE_REQUIRED'); }) {
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
    const body = JSON.parse(String(init.body)) as Body;
    if (body.kind !== 'social_home_revision_author' && body.kind !== 'social_home_revisions') {
      return new Response(JSON.stringify({ data: { sql: fragmentSql(body.kind ?? ''), values: [] } }), { status: 200 });
    }
    bodies.push(body);
    const values = JSON.parse(body.valuesJson ?? '[]') as unknown[];
    const sql = body.kind === 'social_home_revision_author'
      ? `${body.ctePrefix === 'pa:open:0' ? '' : scope().prefix}${readablePostHead('author_id', `${await sourceAccessSql()} AND ${body.runtimePredicate === 'ws:open' ? 'TRUE' : scope().where}`)}`
      : 'SELECT 1';
    return new Response(JSON.stringify({ data: { sql, values } }), { status: 200 });
  }));
}

const ENV_KEYS = [
  'ERPX_APPS_PACKAGE_ENFORCEMENT',
  'ERPX_PROJECTS_PACKAGE_ENFORCEMENT',
  'ERPX_PMS_PACKAGE_ENFORCEMENT',
  'ERPX_ENVIRONMENT',
  'ERPX_DATABASE_MANIFEST',
  'BETTER_AUTH_SECRET',
  'ERPX_NATIVE_PROJECTS_CONFIG',
] as const;

// Enforced package modes require a real runtime env attestation; the dev
// checkout carries one in the ignored .env.local (bun loads it, vitest does
// not). Borrow only the manifest path and secret, never print them.
function loadLocalRuntimeEnv() {
  try {
    const text = readFileSync(resolve(process.cwd(), '.env.local'), 'utf8');
    for (const line of text.split('\n')) {
      const match = /^(ERPX_DATABASE_MANIFEST|BETTER_AUTH_SECRET)=(.*)$/.exec(line.trim());
      if (match && !process.env[match[1]]) process.env[match[1]] = match[2].replace(/^["']|["']$/g, '');
    }
  } catch { /* enforced test asserts below when unavailable */ }
}
let saved: Record<string, string | undefined>;

beforeEach(() => {
  saved = Object.fromEntries(ENV_KEYS.map(k => [k, process.env[k]]));
  for (const k of ENV_KEYS) delete process.env[k];
  process.env.ERPX_NATIVE_COLLABORATION_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44991',
    timeoutMs: 1000,
  });
  process.env.ERPX_NATIVE_PROJECTS_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 1000, holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }] });
  installSeams();
});
afterEach(() => {
  for (const k of ENV_KEYS) {
    if (saved[k] === undefined) delete process.env[k];
    else process.env[k] = saved[k];
  }
  delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
  setIdentityControlReadForTest(undefined);
  setNativeProjectReadTransportForTest(nativeRequest);
  vi.unstubAllGlobals();
});

describe('social-home published-post native reads', () => {
  it('registers the five kinds on the Rust planner with purchase splice validation', () => {
    const planner = src('notification_statement.rs');
    for (const kind of [
      'social_home_posts_by_ids',
      'social_home_feed_ids',
      'social_home_revision_author',
      'social_home_hidden_replay_access',
      'social_home_hidden_replay_access_with_assignment',
    ]) {
      expect(planner).toContain(`"${kind}"`);
    }
    expect(planner).toContain('SELECT p.author_id FROM social_posts p WHERE p.id=? AND p.company_id=?');
    expect(planner).toContain('SOCIAL_HOME_FEED_PMS_SOURCES');
    expect(planner).toContain('SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD');
    expect(planner).toContain('SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE');
    const adapter = src('social-home.ts');
    expect(adapter).toContain("'social_home_posts_by_ids', [...purchase.args, ...ids, companyId, userId, now, now2, assignmentId], { ctePrefix: purchase.prefixKey, runtimePredicate: purchase.whereKey }");
    expect(adapter).toContain("'social_home_feed_ids', [...purchase.args, companyId, userId, now, now2, assignmentId, branchId, branchId2, value, value2, value3, value4, value5, value6, userId2, value7, value8, value9, value10, value11, value12, value13, value14, value15, value16, value17, value18, limit], { ctePrefix: purchase.prefixKey, runtimePredicate: purchase.whereKey }");
    expect(adapter).toContain("'social_home_revision_author', [...purchase.args, id, companyId, userId, now, now2], undefined, { ctePrefix: purchase.prefixKey, runtimePredicate: purchase.whereKey }");
    expect(adapter).toContain("hasAssignment ? 'social_home_hidden_replay_access_with_assignment' : 'social_home_hidden_replay_access', [...purchase.args, id, companyId, userId, now, now2, ...value], undefined, { ctePrefix: purchase.prefixKey, runtimePredicate: purchase.whereKey }");
    expect(adapter).not.toContain('db.prepare');
    expect(adapter).not.toContain('socialPostIdHead');
    expect(adapter).not.toContain('readablePostHead');
    expect(adapter).not.toContain('socialPostByIdPredicate');
    expect(adapter).not.toContain('pmsSourcesSql');
    expect(adapter).not.toContain('socialProjectAudienceName');
    expect(adapter).not.toContain('socialOrganizationAudienceName');
  });

  it('open revision-author scope sends the pa:open:0/ws:open keys and TRUE purchase', async () => {
    const bodies: Body[] = [];
    stubPlanner(bodies);
    const { db, calls } = fakeDb();
    await expect(postRevisionHistory(db, { userId: 'user-1', companyId: 'company-1' } as never, 'post-1')).resolves.toEqual([]);
    expect(bodies).toHaveLength(2);
    expect(bodies[0]).toMatchObject({
      kind: 'social_home_revision_author',
      companyId: 'company-1',
      ctePrefix: 'pa:open:0',
      runtimePredicate: 'ws:open',
    });
    const values = JSON.parse(bodies[0].valuesJson ?? '[]') as unknown[];
    expect(values.slice(0, 3)).toEqual(['post-1', 'company-1', 'user-1']);
    expect(values).toHaveLength(5);
    expect(values[3]).toBe(values[4]);
    expect(sha(calls.sqls[0] ?? '')).toBe('1de00d6139d5a73a05546af51e665e2c52eeab0c82f7f5339ba701544b4021c0');
    expect(calls.binds).toEqual(values);
    expect(bodies[1]).toMatchObject({ kind: 'social_home_revisions' });
  });

  it('enforced revision-author scope splices the purchase prefix and where verbatim in bind order', async () => {
    loadLocalRuntimeEnv();
    expect(process.env.ERPX_DATABASE_MANIFEST).toBeTruthy();
    process.env.ERPX_ENVIRONMENT = 'local';
    process.env.ERPX_APPS_PACKAGE_ENFORCEMENT = 'enforced';
    process.env.ERPX_PROJECTS_PACKAGE_ENFORCEMENT = 'enforced';
    process.env.ERPX_PMS_PACKAGE_ENFORCEMENT = 'enforced';
    const actor = {
      userId: 'user-1', companyId: 'company-1', assignmentId: 'assign-1',
      role: 'admin', branchId: 'branch-1', departmentId: 'dept-1',
    };
    const bodies: Body[] = [];
    const holder: { purchase?: { prefix: string; where: string } } = {};
    stubPlanner(bodies, () => { if (!holder.purchase) throw new Error('ENFORCED_SCOPE_REQUIRED'); return holder.purchase; });
    const { db, calls } = fakeDb();
    const purchase = await workSocialReadScope(db, actor);
    holder.purchase = purchase;
    expect(purchase.prefix).toContain('WITH social_purchase_actor AS MATERIALIZED(');
    expect(purchase.prefixKey).toBe(`pa:selected:${purchase.args.length}:0:0:0`);
    expect(purchase.whereKey).toBe('ws:enforced:enforced:enforced:history:0:0');
    await postRevisionHistory(db, actor as never, 'post-1');
    expect(bodies).toHaveLength(2);
    expect(bodies[0].kind).toBe('social_home_revision_author');
    expect(bodies[0].ctePrefix).toBe(purchase.prefixKey);
    expect(bodies[0].runtimePredicate).toBe(purchase.whereKey);
    const values = JSON.parse(bodies[0].valuesJson ?? '[]') as unknown[];
    expect(values.slice(0, purchase.args.length)).toEqual(purchase.args);
    expect(values.slice(purchase.args.length, purchase.args.length + 3)).toEqual(['post-1', 'company-1', 'user-1']);
    expect(values).toHaveLength(purchase.args.length + 5);
    const expectedSql = `${purchase.prefix}${readablePostHead('author_id', `${await sourceAccessSql()} AND ${purchase.where}`)}`;
    expect(calls.sqls[0]).toBe(expectedSql);
    expect(calls.binds).toEqual(values);
    expect((calls.sqls[0]?.match(/\?/g) ?? []).length).toBe(values.length);
  });
});
