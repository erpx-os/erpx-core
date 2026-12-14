import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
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
const literal = (kind: string) => {
  const match = new RegExp(`^\\s+"${kind}" => ("(?:[^"\\\\]|\\\\.)*"),$`, 'm').exec(planner);
  if (!match) throw new Error(`MISSING_KIND:${kind}`);
  return JSON.parse(match[1]) as string;
};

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
});
afterEach(() => {
  for (const k of ENV_KEYS) {
    if (saved[k] === undefined) delete process.env[k];
    else process.env[k] = saved[k];
  }
  delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
  delete process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG;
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
    expect(feed).toContain("'social_feed',[...purchase.args,context.userId, context.userId, ...scope.bindings, ...followingBindings],{ctePrefix:purchase.prefix,runtimePredicate:`${scope.sql}${await filterSql(context.companyId, filter, topicExists, followFragments)} AND ${purchase.where}`}");
    expect(feed).not.toContain('${purchase.prefix}${head}');
    expect(feed).not.toContain("nativeInboxSqlFragment(context.companyId, 'social_feed_head')");
    const purchases = src('messaging-purchases.ts');
    expect(purchases).toContain("'messaging_purchase_released',[companyId],'allowed',{runtimePredicate:scheduledFeaturePredicate('message_release.company_id','collaboration')}");
    expect(purchases).not.toContain('SELECT ${scheduledFeaturePredicate(');
    const attach = src('messaging-attachment-purchases.ts');
    expect(attach).toContain("nativeCollaborationGuard(database,scope.companyId,'messaging_attachment_guard',key,'messages-file-source',[scope.targetId,scope.companyId,scope.witness,...messagingRoomAccessArgs(actor),actor.companyId,actor.branchId,actor.departmentId,...current.args],{runtimePredicate:`${scheduledFeaturePredicate('message_file_source.company_id','collaboration')}${workforceAnd}${workforceHead}${current.where}${workforceClose}`})");
    expect(attach).not.toContain('messaging_attachment_guard_head');
    expect(attach).not.toContain('assertion(');
  });
});

describe('work-task purchase source native read', () => {
  it('sends the four ordered binds and executes the retired bytes', async () => {
    const opsRs = readFileSync(resolve(process.cwd(), 'modules/operations/server/src/adapters/native_operations_read_sql.rs'), 'utf8');
    const opsSql = /const SQL_PROJECT_SOCIAL_PURCHASE_SOURCES: &str = r#"(.*?)"#;/s.exec(opsRs)?.[1];
    if (!opsSql) throw new Error('MISSING_KIND:operations_rd_project_social_purchase_sources');
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      let kind: string | undefined;
      try { kind = (JSON.parse(String(init.body)) as Body).kind; } catch { kind = undefined; }
      if (kind?.startsWith('social_pms_source_fact_exists_')) {
        return new Response(JSON.stringify({ data: { sql: literal(kind), values: [] } }), { status: 200 });
      }
      return new Response(JSON.stringify({ data: { statements: [{ sql: opsSql, values: [] }] } }), { status: 200 });
    }));
    const expectedSql = `WITH origins AS(SELECT * FROM social_task_origins WHERE task_id=?),ids AS(SELECT post_id id FROM origins UNION SELECT ?::text WHERE ?::text IS NOT NULL),posts AS(SELECT p.* FROM social_posts p JOIN ids ON ids.id=p.id WHERE p.company_id=?)\n SELECT COALESCE((SELECT bool_or(${await workSocialNativePostPredicate('p')}) FROM posts p),false) work_social,\n jsonb_build_object('posts',${workSocialPostsAgg},'comments',${workSocialCommentsAgg('JOIN posts p ON p.id=c.post_id')},'sources',${workSocialSourcesAgg},'revisions',${socialPostRevisionsAgg('JOIN posts p ON p.id=r.post_id')})::text posts_image,\n (SELECT COALESCE(jsonb_agg(to_jsonb(o) ORDER BY o.post_id),'[]'::jsonb)::text FROM origins o) origin_image`;
    expect(sha(expectedSql)).toBe('c0c363b42056c838ef53310185079eefbc123d87e9e50db359f51bdb26f2a774');
    expect(planner).toContain(`jsonb_build_object('posts',${workSocialPostsAgg},'comments',${workSocialCommentsAgg('JOIN posts p ON p.id=c.post_id')},'sources',${workSocialSourcesAgg},'revisions',${socialPostRevisionsAgg('JOIN posts p ON p.id=r.post_id')})::text posts_image`);
    const bodies: Body[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as Body;
      bodies.push(body);
      return new Response(JSON.stringify({ data: { sql: expectedSql, values: JSON.parse(body.valuesJson ?? '[]') } }), { status: 200 });
    }));
    const { db, calls } = fakeDb({ work_social: true, posts_image: '{}', origin_image: '[]' });
    await expect(workTaskSocialPurchaseSource(db, 'company-1', 'task-1')).resolves.toEqual({ workSocial: true, postsImage: '{}', originImage: '[]' });
    expect(bodies[0]).toMatchObject({ kind: 'work_task_social_purchase_source', companyId: 'company-1' });
    expect(calls.sql).toBe(expectedSql);
    expect(calls.binds).toEqual(['task-1', null, null, 'company-1']);
  });
});

describe('draft-policy current probe native read', () => {
  // W345: actorScope is async (native fragment fetches). The draft-policy
  // probe itself still calls actorScope synchronously at this base; the
  // lead fix awaits it there. This pin covers the async actorScope bytes
  // and binds the probe composes.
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
    ]);
    expect(scope.prefix.startsWith(literal('social_purchase_actor_cte_head'))).toBe(true);
    expect(scope.prefix.endsWith(literal('social_purchase_actor_cte_close'))).toBe(true);
    expect(scope.prefix).toContain('workforce_actor_scope WHERE ');
    expect(scope.prefix).toContain('?::text user_id,?::text assignment_id,?::text role,?::text company_id,');
    expect((scope.prefix.match(/\?/g) ?? []).length).toBe(scope.args.length);
    expect(src('work-social-draft-policy.ts')).toContain('actorScope(actor)');
    expect(current).toBeTypeOf('function');
    expect(typeof scheduledFeaturePredicate('company_id', 'collaboration')).toBe('string');
  });
});

describe('handover receipts native read', () => {
  it('open scope executes the retired bytes with the eight ordered binds', async () => {
    const bodies: Body[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as Body;
      if (body.kind?.startsWith('social_post_source_pms_guard_')) {
        return new Response(JSON.stringify({ data: { sql: literal(body.kind), values: [] } }), { status: 200 });
      }
      bodies.push(body);
      const sql = `${body.ctePrefix ?? ''}SELECT p.id "postId",p.version "postVersion",\n ${socialPostRecipientExists('recipient.user_id=?')} "canAcknowledge",\n EXISTS(${socialHandoverAckJoin('1', ' AND ack.user_id=? AND recipient.user_id<>p.author_id')}) acknowledged,\n (SELECT count(*)::int FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id) "recipientCount",\n (${socialHandoverAckJoin('count(*)::int', ' AND recipient.user_id<>p.author_id')}) "acknowledgedCount"\n FROM social_posts p WHERE p.id IN${jsonbTextIds} AND p.company_id=? AND p.state='published' AND p.purpose='handover' AND p.audience_kind='participants' AND ${sourceAccessSql('p', '?::text')} AND ${body.runtimePredicate}`;
      return new Response(JSON.stringify({ data: { sql, values: JSON.parse(body.valuesJson ?? '[]') } }), { status: 200 });
    }));
    const row = { postId: 'post-1' };
    const { db, calls } = fakeDb(null, [row]);
    await expect(readableHandoverReceipts(db, selectedActor as never, ['post-1'])).resolves.toEqual([row]);
    expect(bodies[0]).toMatchObject({ kind: 'readable_handover_receipts', ctePrefix: '', runtimePredicate: 'TRUE' });
    expect(sha(calls.sql ?? '')).toBe('504f1ba1e4d3798cfdb06cbec74c1a176d671d410b4a80c485ff194e408e7e87');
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
      if (body.kind?.startsWith('social_post_source_pms_guard_')) {
        return new Response(JSON.stringify({ data: { sql: literal(body.kind), values: [] } }), { status: 200 });
      }
      bodies.push(body);
      const label = body.kind?.endsWith('_month')
        ? "to_char(to_timestamp(e.at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')"
        : 'e.source_type';
      const sql = `SELECT ${label} label,count(*)::text value FROM (${literal('social_activity_visible_posts')}${body.runtimePredicate}${literal('social_activity_visible_comments')}${literal('social_activity_reply_arm')}${literal('social_activity_mention_arm')}${literal('social_activity_final')}) e WHERE e.at>=? AND e.at<? GROUP BY 1 ORDER BY 1`;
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
    expect(bodies[0].runtimePredicate).toBe((await socialPostScope(selectedActor as never)).sql);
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
    vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
      urls.push(String(url));
      const body = JSON.parse(String(init.body)) as Body & Record<string, unknown>;
      bodies.push(body);
      return String(url).includes('/collaboration/notification-statement')
        ? new Response(JSON.stringify({ data: { sql: 'GUARD_SQL', values: JSON.parse(body.valuesJson ?? '[]') } }), { status: 200 })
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
    await guard.withContext({ db, companyId: 'company-1', key: 'key-1', now: 1 }).run();
    expect(bodies[0]).toMatchObject({ kind: 'messaging_attachment_guard', runtimePredicate: runtime, valuesJson: JSON.stringify(binds) });
    expect(urls[1]).toContain('/workflow/');
    expect(calls).toEqual(['SELECT 1']);
  });
});
