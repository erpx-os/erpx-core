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
import { postRevisionHistory } from '../../../modules/collaboration/server/src/adapters/social-home';
// Lane 149 retired readablePostHead; the local literal is the exact retired
// rendering, pinned against the native planner bytes in the test below.
const readablePostHead = (cols: string, tail: string) => `SELECT p.${cols} FROM social_posts p WHERE p.id=? AND p.company_id=? AND ${tail}`;
import { sourceAccessSql } from '../../../modules/collaboration/server/src/public/social-source-policy';
import { workSocialReadScope } from '../../../modules/collaboration/server/src/public/work-social-read-policy';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, 'adapters', f), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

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

function stubPlanner(bodies: Body[]) {
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
    const body = JSON.parse(String(init.body)) as Body;
    bodies.push(body);
    const values = JSON.parse(body.valuesJson ?? '[]') as unknown[];
    const sql = body.kind === 'social_home_revision_author'
      ? `${body.ctePrefix ?? ''}${readablePostHead('author_id', `${sourceAccessSql()} AND ${body.runtimePredicate}`)}`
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
});
afterEach(() => {
  for (const k of ENV_KEYS) {
    if (saved[k] === undefined) delete process.env[k];
    else process.env[k] = saved[k];
  }
  delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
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
    expect(adapter).toContain("'social_home_posts_by_ids', [...purchase.args, ...ids, companyId, userId, now, now2, assignmentId], { ctePrefix: purchase.prefix, runtimePredicate: purchase.where }");
    expect(adapter).toContain("'social_home_feed_ids', [...purchase.args, companyId, userId, now, now2, assignmentId, branchId, branchId2, value, value2, value3, value4, value5, value6, userId2, value7, value8, value9, value10, value11, value12, value13, value14, value15, value16, value17, value18, limit], { ctePrefix: purchase.prefix, runtimePredicate: purchase.where }");
    expect(adapter).toContain("'social_home_revision_author', [...purchase.args, id, companyId, userId, now, now2], undefined, { ctePrefix: purchase.prefix, runtimePredicate: purchase.where }");
    expect(adapter).toContain("hasAssignment ? 'social_home_hidden_replay_access_with_assignment' : 'social_home_hidden_replay_access', [...purchase.args, id, companyId, userId, now, now2, ...value], undefined, { ctePrefix: purchase.prefix, runtimePredicate: purchase.where }");
    expect(adapter).not.toContain('db.prepare');
    expect(adapter).not.toContain('socialPostIdHead');
    expect(adapter).not.toContain('readablePostHead');
    expect(adapter).not.toContain('socialPostByIdPredicate');
    expect(adapter).not.toContain('pmsSourcesSql');
    expect(adapter).not.toContain('socialProjectAudienceName');
    expect(adapter).not.toContain('socialOrganizationAudienceName');
  });

  it('open revision-author scope sends the empty prefix kind and TRUE purchase', async () => {
    const bodies: Body[] = [];
    stubPlanner(bodies);
    const { db, calls } = fakeDb();
    await expect(postRevisionHistory(db, { userId: 'user-1', companyId: 'company-1' } as never, 'post-1')).resolves.toEqual([]);
    expect(bodies).toHaveLength(2);
    expect(bodies[0]).toMatchObject({
      kind: 'social_home_revision_author',
      companyId: 'company-1',
      ctePrefix: '',
      runtimePredicate: 'TRUE',
    });
    const values = JSON.parse(bodies[0].valuesJson ?? '[]') as unknown[];
    expect(values.slice(0, 3)).toEqual(['post-1', 'company-1', 'user-1']);
    expect(values).toHaveLength(5);
    expect(values[3]).toBe(values[4]);
    expect(sha(calls.sqls[0] ?? '')).toBe('004b1c03a02c3885004f98cbf6f63a230a2cd7727c651a1de7062e71df44bc3d');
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
    stubPlanner(bodies);
    const { db, calls } = fakeDb();
    const purchase = await workSocialReadScope(db, actor);
    expect(purchase.prefix).toContain('WITH social_purchase_actor AS MATERIALIZED(');
    await postRevisionHistory(db, actor as never, 'post-1');
    expect(bodies).toHaveLength(2);
    expect(bodies[0].kind).toBe('social_home_revision_author');
    expect(bodies[0].ctePrefix).toBe(purchase.prefix);
    expect(bodies[0].runtimePredicate).toBe(purchase.where);
    const values = JSON.parse(bodies[0].valuesJson ?? '[]') as unknown[];
    expect(values.slice(0, purchase.args.length)).toEqual(purchase.args);
    expect(values.slice(purchase.args.length, purchase.args.length + 3)).toEqual(['post-1', 'company-1', 'user-1']);
    expect(values).toHaveLength(purchase.args.length + 5);
    const expectedSql = `${purchase.prefix}${readablePostHead('author_id', `${sourceAccessSql()} AND ${purchase.where}`)}`;
    expect(calls.sqls[0]).toBe(expectedSql);
    expect(calls.binds).toEqual(values);
    expect((calls.sqls[0]?.match(/\?/g) ?? []).length).toBe(values.length);
  });
});
