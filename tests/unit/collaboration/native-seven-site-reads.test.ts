import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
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
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { workTaskSocialPurchaseSource } from '../../../modules/collaboration/server/src/adapters/work-task-purchase-source';
import { current } from '../../../modules/collaboration/server/src/adapters/work-social-draft-policy';
import { readableHandoverReceipts } from '../../../modules/collaboration/server/src/adapters/handover-receipts';
import { readExecutiveMetricProjection } from '../../../modules/collaboration/server/src/adapters/executive-metric-projections';
import { nativeCollaborationGuard } from '../../../modules/collaboration/server/src/adapters/native-owner-read';
import { actorScope } from '../../../modules/collaboration/server/src/adapters/work-social-read-policy';
import { scheduledFeaturePredicate } from '../../../modules/pms/server/src/public/feature-availability';
import { socialPostScope, sourceAccessSql } from '../../../modules/collaboration/server/src/public/social-source-policy';
import { workSocialNativePostPredicate } from '../../../modules/collaboration/server/src/adapters/work-social-source';
import { setNativeProjectReadTransportForTest } from '../../../modules/projects/server/src/adapters/native-projects-read';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
// Lane 149 retired the TS fragment generators; the literals below are the
// exact retired renderings, pinned against the Rust planner plan bytes.
const workSocialPostsAgg = '(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM posts p)';
const workSocialCommentsAgg = (tail: string) => `(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c ${tail})`;
const workSocialSourcesAgg = '(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.post_id,s.ordinal) FROM social_post_sources s JOIN posts p ON p.id=s.post_id)';
const socialPostRevisionsAgg = (tail: string) => `(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r ${tail})`;
const socialPostRecipientExists = (tail: string) => `EXISTS(SELECT 1 FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id AND ${tail})`;
const socialHandoverAckJoin = (projection: string, tail: string) => `SELECT ${projection} FROM social_handover_acknowledgements ack JOIN social_post_participants recipient ON recipient.post_id=ack.post_id AND recipient.user_id=ack.user_id WHERE ack.post_id=p.id AND ack.post_version=p.version${tail}`;
const jsonbTextIds = '(SELECT jsonb_array_elements_text(?::jsonb))';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const adapters = resolve(root, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const planner = src('notification_statement.rs');
const literal = (kind: string): string => {
  const simple = new RegExp(`"${kind}" => ("(?:[^"\\\\]|\\\\.)*"),`).exec(planner);
  if (simple) return JSON.parse(simple[1]) as string;
  const block = new RegExp(`"${kind}" => \\{\\s*("(?:[^"\\\\]|\\\\.)*")\\s*\\}`).exec(planner);
  if (block) return JSON.parse(block[1]) as string;
  throw new Error(`MISSING_KIND:${kind}`);
};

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

function installSeams() {
  setIdentityControlReadForTest(async (kind) => ({ sql: rustSql('modules/identity-access/server/src/adapters/control_read_plan.rs', kind), values: [] }));
  setNativeProjectReadTransportForTest(async (_url, init) => {
    const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
    return new Response(JSON.stringify({ data: { statements: [{ sql: rustSql('modules/projects/server/src/adapters/native_read_sql.rs', body.kind), values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
  });
}

type Body = { kind?: string; valuesJson?: string; ctePrefix?: string; runtimePredicate?: string; companyId?: string };

function fakeDb(first: unknown = null, rows: unknown[] = []) {
  const calls: { sql?: string; binds?: unknown[] } = {};
  const db = {
    prepare(sql: string) {
      calls.sql = sql;
      return {
        bind(...values: unknown[]) {
          calls.binds = values;
          return {
            async first() { return first; },
            async all() { return { results: rows }; },
            async run() { return { results: [] }; },
          };
        },
      };
    },
    async batch() { return []; },
  } as unknown as SqlDatabase;
  return { db, calls };
}

const ENV_KEYS = [
  'ERPX_APPS_PACKAGE_ENFORCEMENT',
  'ERPX_PROJECTS_PACKAGE_ENFORCEMENT',
  'ERPX_PMS_PACKAGE_ENFORCEMENT',
  'ERPX_ENVIRONMENT',
  'ERPX_DATABASE_MANIFEST',
  'BETTER_AUTH_SECRET',
  'ERPX_NATIVE_OPERATIONS_READ_CONFIG',
  'ERPX_NATIVE_PROJECTS_CONFIG',
] as const;
let saved: Record<string, string | undefined>;
beforeEach(() => {
  saved = Object.fromEntries(ENV_KEYS.map(k => [k, process.env[k]]));
  for (const k of ENV_KEYS) delete process.env[k];
  process.env.ERPX_NATIVE_COLLABORATION_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44991',
    timeoutMs: 1000,
  });
  process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:44991', timeoutMs: 1000, holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company-1' }] });
  process.env.ERPX_NATIVE_PROJECTS_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 1000, holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }] });
  installSeams();
});
afterEach(() => {
  for (const k of ENV_KEYS) {
    if (saved[k] === undefined) delete process.env[k];
    else process.env[k] = saved[k];
  }
  delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
  delete process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG;
  setIdentityControlReadForTest(undefined);
  setNativeProjectReadTransportForTest(nativeRequest);
  vi.unstubAllGlobals();
});

const selectedActor = {
  userId: 'user-1', companyId: 'company-1', branchId: 'branch-1', departmentId: 'dept-1',
  assignmentId: 'assign-1', role: 'owner',
};

describe('seven-site native reads registry', () => {
  it('registers all eight owner kinds', () => {
    for (const kind of [
      'work_task_social_purchase_source',
      'work_social_draft_policy_current',
      'social_feed',
      'messaging_purchase_released',
      'messaging_attachment_guard',
      'readable_handover_receipts',
      'executive_metric_collaboration_thread_activity_month',
      'executive_metric_collaboration_thread_activity_default',
    ]) expect(planner).toContain(`"${kind}"`);
  });

  it('routes feed, released and attachment guard through the new kinds', () => {
    const feed = src('social.ts');
    expect(feed).toContain("'social_feed',[...purchase.args,context.userId, context.userId, ...scope.bindings, ...followingBindings],{ctePrefix:purchase.prefixKey,runtimePredicate:`${purchase.whereKey}|scope:${context.departmentId?'department':'branch'}:${context.assignmentId?1:0}|filter:${filter==='records'?'record':filter==='all'?'':filter}`}");
    expect(feed).not.toContain('${purchase.prefix}${head}');
    expect(feed).not.toContain("nativeInboxSqlFragment(context.companyId, 'social_feed_head')");
    const purchases = src('messaging-purchases.ts');
    expect(purchases).toContain("'messaging_purchase_released',[companyId],'allowed')");
    expect(purchases).not.toContain('SELECT ${scheduledFeaturePredicate(');
    const attach = src('messaging-attachment-purchases.ts');
    expect(attach).toContain("nativeCollaborationGuard(database,scope.companyId,'messaging_attachment_guard',key,'messages-file-source',[scope.targetId,scope.companyId,scope.witness,...messagingRoomAccessArgs(actor),actor.companyId,actor.branchId,actor.departmentId,...current.args])");
    expect(attach).not.toContain('messaging_attachment_guard_head');
    expect(attach).not.toContain('assertion(');
  });
});

describe('work-task purchase source native read', () => {
  it('sends the four ordered binds and executes the retired bytes', async () => {
    const bodies: Body[] = [];
    let expectedSql = '';
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as Body;
      if (body.kind !== 'work_task_social_purchase_source') {
        return new Response(JSON.stringify({ data: { sql: literal(body.kind ?? ''), values: [] } }), { status: 200 });
      }
      bodies.push(body);
      return new Response(JSON.stringify({ data: { sql: expectedSql, values: JSON.parse(body.valuesJson ?? '[]') } }), { status: 200 });
    }));
    expectedSql = `WITH origins AS(SELECT * FROM social_task_origins WHERE task_id=?),ids AS(SELECT post_id id FROM origins UNION SELECT ?::text WHERE ?::text IS NOT NULL),posts AS(SELECT p.* FROM social_posts p JOIN ids ON ids.id=p.id WHERE p.company_id=?)\n SELECT COALESCE((SELECT bool_or(${await workSocialNativePostPredicate('p')}) FROM posts p),false) work_social,\n jsonb_build_object('posts',${workSocialPostsAgg},'comments',${workSocialCommentsAgg('JOIN posts p ON p.id=c.post_id')},'sources',${workSocialSourcesAgg},'revisions',${socialPostRevisionsAgg('JOIN posts p ON p.id=r.post_id')})::text posts_image,\n (SELECT COALESCE(jsonb_agg(to_jsonb(o) ORDER BY o.post_id),'[]'::jsonb)::text FROM origins o) origin_image`;
    expect(sha(expectedSql)).toBe('c0c363b42056c838ef53310185079eefbc123d87e9e50db359f51bdb26f2a774');
    expect(planner).toContain(`jsonb_build_object('posts',${workSocialPostsAgg},'comments',${workSocialCommentsAgg('JOIN posts p ON p.id=c.post_id')},'sources',${workSocialSourcesAgg},'revisions',${socialPostRevisionsAgg('JOIN posts p ON p.id=r.post_id')})::text posts_image`);
    const { db, calls } = fakeDb({ work_social: true, posts_image: '{}', origin_image: '[]' });
    await expect(workTaskSocialPurchaseSource(db, 'company-1', 'task-1')).resolves.toEqual({ workSocial: true, postsImage: '{}', originImage: '[]' });
    expect(bodies[0]).toMatchObject({ kind: 'work_task_social_purchase_source', companyId: 'company-1' });
    expect(calls.sql).toBe(expectedSql);
    expect(calls.binds).toEqual(['task-1', null, null, 'company-1']);
  });
});

describe('draft-policy current probe native read', () => {
  it('splices the actor prefix from native fragments with the original binds', async () => {
    const bodies: Body[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as Body;
      bodies.push(body);
      const sql = literal(body.kind ?? '');
      return new Response(JSON.stringify({ data: { sql, values: JSON.parse(body.valuesJson ?? '[]') } }), { status: 200 });
    }));
    const scope = await actorScope(selectedActor as never);
    expect(bodies.map(b => b.kind)).toEqual([
      'social_purchase_actor_cte_head',
      'social_purchase_actor_cte_close',
      'workforce_actor_scope_exists_head',
      'social_purchase_actor_cte_now_where',
      'social_purchase_actor_cte_unselected_head',
    ]);
    expect(scope.prefix.startsWith(literal('social_purchase_actor_cte_head'))).toBe(true);
    expect(scope.prefix.endsWith(literal('social_purchase_actor_cte_close'))).toBe(true);
    expect(scope.prefix).toContain('workforce_actor_scope WHERE ');
    expect(scope.prefix).toContain('?::text user_id,?::text assignment_id,?::text role,?::text company_id,');
    expect((scope.prefix.match(/\?/g) ?? []).length).toBe(scope.args.length);
    expect(scope.prefixKey).toBe(`pa:selected:${scope.args.length}:0:0:0`);
    expect(src('work-social-draft-policy.ts')).toContain('await actorScope(actor)');
    expect(src('work-social-draft-policy.ts')).toContain('{ctePrefix:scope.prefixKey}');
    expect(current).toBeTypeOf('function');
    expect(typeof scheduledFeaturePredicate('company_id', 'collaboration')).toBe('string');
  });
});

describe('handover receipts native read', () => {
  it('open scope executes the retired bytes with the eight ordered binds', async () => {
    const bodies: Body[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as Body;
      if (body.kind !== 'readable_handover_receipts') {
        return new Response(JSON.stringify({ data: { sql: literal(body.kind ?? ''), values: [] } }), { status: 200 });
      }
      bodies.push(body);
      const sql = `SELECT p.id "postId",p.version "postVersion",\n ${socialPostRecipientExists('recipient.user_id=?')} "canAcknowledge",\n EXISTS(${socialHandoverAckJoin('1', ' AND ack.user_id=? AND recipient.user_id<>p.author_id')}) acknowledged,\n (SELECT count(*)::int FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id) "recipientCount",\n (${socialHandoverAckJoin('count(*)::int', ' AND recipient.user_id<>p.author_id')}) "acknowledgedCount"\n FROM social_posts p WHERE p.id IN${jsonbTextIds} AND p.company_id=? AND p.state='published' AND p.purpose='handover' AND p.audience_kind='participants' AND ${await sourceAccessSql('p', '?::text')} AND TRUE`;
      return new Response(JSON.stringify({ data: { sql, values: JSON.parse(body.valuesJson ?? '[]') } }), { status: 200 });
    }));
    const row = { postId: 'post-1' };
    const { db, calls } = fakeDb(null, [row]);
    await expect(readableHandoverReceipts(db, selectedActor as never, ['post-1'])).resolves.toEqual([row]);
    expect(bodies[0]).toMatchObject({ kind: 'readable_handover_receipts', ctePrefix: 'pa:open:0', runtimePredicate: 'ws:open' });
    expect(sha(calls.sql ?? '')).toBe('ab10d44ad7f43d9a905e87339bb19107559685369b204d79eda0d13819499108');
    expect(planner).toContain('recipient = "EXISTS(SELECT 1 FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id AND recipient.user_id=?)"');
    expect(planner).toContain('ack_one = "SELECT 1 FROM social_handover_acknowledgements ack JOIN social_post_participants recipient ON recipient.post_id=ack.post_id AND recipient.user_id=ack.user_id WHERE ack.post_id=p.id AND ack.post_version=p.version AND ack.user_id=? AND recipient.user_id<>p.author_id"');
    expect(planner).toContain('ack_count = "SELECT count(*)::int FROM social_handover_acknowledgements ack JOIN social_post_participants recipient ON recipient.post_id=ack.post_id AND recipient.user_id=ack.user_id WHERE ack.post_id=p.id AND ack.post_version=p.version AND recipient.user_id<>p.author_id"');
    expect(planner).toContain('p.id IN(SELECT jsonb_array_elements_text(?::jsonb))');
    const values = JSON.parse(bodies[0].valuesJson ?? '[]') as unknown[];
    expect(values.slice(0, 5)).toEqual(['user-1', 'user-1', '["post-1"]', 'company-1', 'user-1']);
    expect(values.slice(7)).toEqual(['assign-1']);
    expect(calls.binds).toEqual(values);
  });
});

describe('executive thread-activity metric native read', () => {
  const filters = { from: '2026-01-01', to: '2026-01-31', currency: 'THB' } as never;
  function stubMetric(bodies: Body[], calls: { sql?: string }) {
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as Body;
      if (body.kind !== 'executive_metric_collaboration_thread_activity_month' && body.kind !== 'executive_metric_collaboration_thread_activity_default') {
        return new Response(JSON.stringify({ data: { sql: literal(body.kind ?? ''), values: [] } }), { status: 200 });
      }
      bodies.push(body);
      const label = body.kind?.endsWith('_month')
        ? "to_char(to_timestamp(e.at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')"
        : 'e.source_type';
      const scopeSql = (await socialPostScope(selectedActor as never)).sql;
      const sql = `SELECT ${label} label,count(*)::text value FROM (${literal('social_activity_visible_posts')}${scopeSql}${literal('social_activity_visible_comments')}${literal('social_activity_reply_arm')}${literal('social_activity_mention_arm')}${literal('social_activity_final')}) e WHERE e.at>=? AND e.at<? GROUP BY 1 ORDER BY 1`;
      calls.sql = sql;
      return new Response(JSON.stringify({ data: { sql, values: JSON.parse(body.valuesJson ?? '[]') } }), { status: 200 });
    }));
  }

  it('month breakdown splices the post scope and executes the grouped bytes', async () => {
    const bodies: Body[] = [];
    const seen: { sql?: string } = {};
    stubMetric(bodies, seen);
    const { db, calls } = fakeDb(null, [{ label: '2026-01', value: '1' }]);
    const out = await readExecutiveMetricProjection(db, selectedActor as never, 'collaboration-thread-activity', filters, 'month');
    expect(out.raw).toEqual([{ label: '2026-01', value: '1' }]);
    expect(bodies[0].kind).toBe('executive_metric_collaboration_thread_activity_month');
    expect(bodies[0].runtimePredicate).toBe('scope:department:1');
    const values = JSON.parse(bodies[0].valuesJson ?? '[]') as unknown[];
    expect(values.slice(-2)).toEqual([Date.parse('2026-01-01'), Date.parse('2026-01-31') + 86400000]);
    expect(sha(calls.sql ?? '')).toBe('c708bb680e45ac5b5b81d7b0fd12ec0e56d88c83973f9127540aa335483dd06d');
    expect(calls.binds).toEqual(values);
  });

  it('default breakdown uses the source-type label kind', async () => {
    const bodies: Body[] = [];
    const seen: { sql?: string } = {};
    stubMetric(bodies, seen);
    const { db, calls } = fakeDb(null, []);
    await readExecutiveMetricProjection(db, selectedActor as never, 'collaboration-thread-activity', filters, 'branch');
    expect(bodies[0].kind).toBe('executive_metric_collaboration_thread_activity_default');
    expect(sha(calls.sql ?? '')).toBe('03f08a914244671ed2c7c7a040a5840fc17e2aee963f8b799626c34c4bcd197e');
  });

  it('an unregistered metric id keeps the retired empty statement without a planner call', async () => {
    const bodies: Body[] = [];
    const seen: { sql?: string } = {};
    stubMetric(bodies, seen);
    const { db, calls } = fakeDb(null, []);
    const out = await readExecutiveMetricProjection(db, selectedActor as never, 'unknown-metric' as never, filters, 'month');
    expect(out.raw).toEqual([]);
    expect(bodies).toHaveLength(0);
    expect(calls.sql).toBe('');
    expect(calls.binds).toEqual([]);
  });
});

describe('attachment guard fragment channel', () => {
  it('plans the guard with the joined runtime predicate before the workflow assertion', async () => {
    process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:44991', timeoutMs: 1000 });
    const urls: string[] = [];
    const bodies: Body[] = [];
    const kindStart = planner.indexOf('if kind == "messaging_attachment_guard"');
    if (kindStart < 0) throw new Error('MISSING_KIND:messaging_attachment_guard');
    const kindEnd = planner.indexOf('if kind == "readable_handover_receipts"', kindStart);
    if (kindEnd < 0) throw new Error('MISSING_KIND:messaging_attachment_guard');
    const block = planner.slice(kindStart, kindEnd);
    const constText = (name: string): string => {
      const raw = new RegExp(`const ${name}: &str = r#"(.*?)"#;`, 's').exec(block);
      if (raw) return raw[1];
      const esc = new RegExp(`const ${name}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`).exec(block);
      if (esc) return JSON.parse(esc[1]) as string;
      throw new Error(`MISSING_CONST:${name}`);
    };
    const sched = /fn scheduled\(company: &str, module: &str\) -> String \{\s*format!\("((?:[^"\\]|\\.)*)"/.exec(planner);
    if (!sched) throw new Error('MISSING_SCHEDULED:messaging_attachment_guard');
    const scheduled = (JSON.parse(`"${sched[1]}"`) as string).replace('{company}', 'message_file_source.company_id').replace('{module}', 'collaboration');
    const cwStart = planner.indexOf('fn current_where(authority: bool, hr: bool)');
    if (cwStart < 0) throw new Error('MISSING_CURRENT_WHERE:messaging_attachment_guard');
    const cwBlock = planner.slice(cwStart, planner.indexOf('\nfn flag(', cwStart));
    const base = /let mut text = ("(?:[^"\\]|\\.)*")\.to_owned\(\);/.exec(cwBlock);
    if (!base) throw new Error('MISSING_CURRENT_BASE:messaging_attachment_guard');
    const pushes = [...cwBlock.matchAll(/text\.push_str\(("(?:[^"\\]|\\.)*")\)/g)];
    if (pushes.length < 3) throw new Error('MISSING_CURRENT_PUSHES:messaging_attachment_guard');
    const currentWhere = (JSON.parse(base[1]) as string) + pushes.slice(0, 3).map(m => JSON.parse(m[1]) as string).join('');
    const guardSql = `${constText('HEAD')}${constText('SOURCE')}${constText('ROOM')}${constText('ACCESS')}) AND ${scheduled} AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ${currentWhere}))`;
    vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
      urls.push(String(url));
      const body = JSON.parse(String(init.body)) as Body & Record<string, unknown>;
      bodies.push(body);
      return String(url).includes('/collaboration/notification-statement')
        ? new Response(JSON.stringify({ data: { sql: guardSql, values: JSON.parse(body.valuesJson ?? '[]') } }), { status: 200 })
        : new Response(JSON.stringify({ data: { sql: 'SELECT 1', values: [], changes: 1 } }), { status: 200 });
    }));
    const calls: string[] = [];
    const db = {
      prepare(sql: string) {
        calls.push(sql);
        return { bind() { return { async run() { return { results: [], success: true, meta: { changes: 1, duration: 0 } }; } }; } };
      },
    } as unknown as SqlDatabase;
    const binds = ['room-1', 'company-1', 'witness-1'];
    const runtime = "TRUE AND EXISTS(SELECT 1 FROM workforce_actor_scope WHERE company_id=?)";
    const guard = nativeCollaborationGuard(db, 'company-1', 'messaging_attachment_guard', 'key-1', 'messages-file-source', binds, { runtimePredicate: runtime });
    const flush = { db, companyId: 'company-1', key: 'key-1', now: 1, userId: 'user-1', assignmentId: 'assign-1' };
    await guard.withContext(flush).run();
    expect(bodies[0]).toMatchObject({ kind: 'messaging_attachment_guard', runtimePredicate: runtime, valuesJson: JSON.stringify(binds) });
    expect(urls[1]).toContain('/workflow/');
    expect(calls).toEqual(['SELECT 1']);
  });
});
