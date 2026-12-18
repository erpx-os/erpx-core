import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
vi.mock('server-only', () => ({}));
// Fakes for the nativeCollaborationCommit guard-flush tests below. A fake
// database reproduces the driver batch contract: only statements prepared
// on that same database instance may batch, anything else is cross-db.
const guardFx = vi.hoisted(() => {
  const state = {
    order: [] as string[],
    nativeCalls: [] as Array<{ kind: string; values: readonly unknown[] }>,
    failLabel: null as string | null,
    failError: null as Error | null,
  };
  const result = () => ({ results: [] as Array<Record<string, unknown>>, success: true, meta: { changes: 1, duration: 0 } });
  const maybeFail = (label: string) => {
    if (state.failLabel === label) throw state.failError ?? new Error(label);
  };
  function db(label: string) {
    const database = {
      label,
      prepare(sql: string) {
        const statement = {
          sql,
          database,
          bind(...args: unknown[]) {
            return { ...statement, args };
          },
          async run() { state.order.push(`run:${label}:${sql}`); maybeFail(sql); return result(); },
          async first() { return null; },
          async all() { return result(); },
          async raw() { return []; },
        };
        return statement;
      },
      async batch(statements: Array<{ sql?: unknown; database?: unknown }>) {
        if (statements.some((statement) => typeof statement.sql !== 'string' || statement.database !== database)) throw new Error('CROSS_DATABASE_TRANSACTION');
        state.order.push(`batch:${label}:${statements.map((statement) => String(statement.sql)).join(',')}`);
        return statements.map(() => result());
      },
      async exec() { return { count: 1, duration: 0 }; },
    };
    return database;
  }
  function lazy(captured: { label: string }, label: string) {
    const descriptor = {
      bind() { return descriptor; },
      async run() { state.order.push(`lazy:${label}@${captured.label}`); maybeFail(label); return result(); },
      async first() { await descriptor.run(); return null; },
      async all() { return descriptor.run(); },
      async raw() { return []; },
    };
    return descriptor;
  }
  function marker(label: string) {
    let context: { db?: { label: string } } | undefined;
    const descriptor = {
      __nativeWrite: true,
      kind: label,
      values: [] as unknown[],
      withContext(next: { db?: { label: string } }) { context = next; return descriptor; },
      bind() { return descriptor; },
      async run() { state.order.push(`marker:${label}@${context?.db?.label}`); maybeFail(label); return result(); },
      async first() { await descriptor.run(); return null; },
      async all() { return descriptor.run(); },
      async raw() { return []; },
    };
    return descriptor;
  }
  return { state, result, db, lazy, marker };
});
vi.mock('@erpx/identity-access-server/public/iam-store', () => ({
  iamMutationGuards: (database: { label: string }) => [guardFx.lazy(database, 'iam-lazy')],
}));
vi.mock('@erpx/identity-access-server/public/workflow-command-authority', () => ({
  createWorkflowCommandGuards: () => ({
    workflowWorkContextGuards: () => [],
    workflowAssignmentGuard: () => guardFx.marker('assignment-marker'),
  }),
  workflowActiveContext: async () => null,
  workflowActiveGrant: async () => false,
}));
vi.mock('@erpx/workflow-server/public/command-guards', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@erpx/workflow-server/public/command-guards')>();
  return { ...actual, workContextGuards: (database: { label: string }) => [guardFx.lazy(database, 'work-context-lazy')] };
});
vi.mock('@erpx/workflow-server/public/command-policies', () => ({
  prepareOwnerCommandStatements: async (_db: unknown, _actor: unknown, _key: string, _operation: string, _input: unknown, _recordId: string, _version: number, effects: unknown) => effects,
}));
vi.mock('@erpx/workflow-server/public/commands', () => ({
  replayCommand: async () => null,
}));
vi.mock('@erpx/workflow-server/public/command-assertion-effects', () => ({
  clearWorkflowCommandAssertions: () => ({
    run: async () => { guardFx.state.order.push('clear-assertions'); return guardFx.result(); },
  }),
}));
vi.mock('@erpx/collaboration-server/adapters/native-owner-write', () => ({
  isNativeOwnerWrite: (value: unknown) => !!value && typeof value === 'object' && (value as { __collabWrite?: unknown }).__collabWrite === true,
}));
vi.mock('@erpx/collaboration-server/adapters/native-collaboration-command', () => ({
  nativeCollaborationCommand: async (_actor: unknown, kind: string, values: readonly unknown[]) => {
    guardFx.state.nativeCalls.push({ kind, values });
    guardFx.state.order.push(`native:${kind}`);
    return {};
  },
}));
import {
  nativeCollaborationGuard,
  nativeOwnerReadAll,
  nativeOwnerReadFirst,
  nativeOwnerReadPlan,
} from '../../../modules/collaboration/server/src/adapters/native-owner-read';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import { planSql } from '../../support/collaboration/native-plan';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, 'adapters', f), 'utf8');
const purchases = src('work-social-purchases.ts');
const planner = src('notification_statement.rs');

const plannerSql = (kind: string): string => {
  const start = planner.indexOf(`"${kind}" =>`);
  if (start < 0) throw new Error(`MISSING_KIND:${kind}`);
  const m = /=>\s*\{\s*("(?:[^"\\]|\\.)*")\s*\}/.exec(planner.slice(start, start + 8192));
  if (!m) throw new Error(`MISSING_BLOCK:${kind}`);
  return JSON.parse(m[1]) as string;
};

const READS = [
  [
    'work_social_receipts_witness',
    'SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.command_id)::text image FROM command_receipts receipt WHERE receipt.command_id IN(?,?,?)',
  ],
  [
    'work_social_ai_phase_row',
    'SELECT d.actor_id,d.post_id,d.source_hash,d.actor_json,d.state draft_state,u.company_id,u.actor_id usage_actor,u.state usage_state FROM social_ai_drafts d JOIN social_ai_usage u ON u.id=d.id WHERE d.id=?',
  ],
] as const;

describe('Work Social guard reads on the native planner', () => {
  it('planner owns the remaining guard SQL literals byte for byte', () => {
    for (const [kind, sql] of READS) {
      expect(plannerSql(kind)).toBe(sql);
      expect((sql.match(/SELECT /g) ?? []).length).toBeGreaterThanOrEqual(1);
    }
  });

  it('adapter sends only kind + ordered values for the live guard reads', () => {
    expect(purchases).toContain(`ownerRead(database,actor.companyId,'work_social_ai_phase_row'`);
    expect(purchases).not.toContain('work_social_receipts_witness');
    expect(purchases).not.toContain('SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.command_id)');
    expect(purchases).not.toContain('work_social_draft_read');
    expect(purchases).not.toContain('SELECT d.actor_id,d.post_id,d.source_hash');
    expect(purchases).toContain('nativeSystemNotificationStatement(db, company,');
    expect(purchases).toContain('values_json: JSON.stringify(values)');
  });

  it('leaves queue lock/claim/finalize reads protected', () => {
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).toContain("'work_social_unclaimable_finalized_count'");
  });

  it('fam19 segment glue and comment residue stay out of TS', () => {
    expect(purchases).toContain("'work_social_queued_reply_predicate_close'");
    expect(purchases).not.toContain(`"->>'userId' user_id,"`);
    const source = src('work-social-source.ts');
    expect(source).toContain("'work_social_native_post_excluded_head'");
    expect(source).not.toContain('.id AND NOT (');
    expect(src('native-command-commit.ts')).not.toContain('executeCommand');
    expect(src('handover-receipts.ts')).not.toMatch(/\bSELECT\b/);
  });
});

describe('retirement:ts-statements', () => {
  it('drops 284 -> 279 with the guard-read family retired', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBe(0);
    expect(total).toBeLessThan(284);
  });
});

const OWNER_READS = [
  ['social_home_teams', 'SELECT t.id,t.name FROM messaging_teams t WHERE t.company_id=? AND NOT t.organization_managed\n      AND EXISTS(SELECT 1 FROM messaging_team_members m WHERE m.team_id=t.id AND m.user_id=?) ORDER BY t.name,t.id LIMIT 100'],
  ['social_home_draft_comment_exists', 'SELECT 1 FROM social_post_drafts WHERE id=? AND comment_parent_post_id IS NOT NULL'],
  ['social_home_draft_rich_exists', 'SELECT 1 FROM social_post_drafts WHERE id=? AND rich_content_json IS NOT NULL'],
  ['social_home_draft_publish_read', 'SELECT * FROM social_post_drafts WHERE id=? AND company_id=? AND author_id=?'],
  ['social_home_revisions', 'SELECT prior_version,action,body,created_at FROM social_post_revisions\n    WHERE post_id=? ORDER BY prior_version DESC'],
  ['social_home_comment', 'SELECT author_id,author_kind,state,version,rich_content_json,mentions_json FROM social_comments WHERE id=? AND post_id=?'],
  ['work_social_draft_post', 'SELECT COALESCE(published_post_id,comment_parent_post_id,edit_post_id) id FROM social_post_drafts WHERE id=? AND company_id=?'],
  ['work_social_command_receipt', 'SELECT operation,actor_id,record_id FROM command_receipts WHERE command_id=?'],
  ['work_social_ai_phase_identity', "SELECT jsonb_build_object('draft',(SELECT to_jsonb(d)-ARRAY['state','result_json'] FROM social_ai_drafts d WHERE d.id=?),'usage',(SELECT to_jsonb(u)-ARRAY['state','input_tokens','output_tokens','lease_until'] FROM social_ai_usage u WHERE u.id=?),'reply',(SELECT to_jsonb(r)-ARRAY['state','error','error_code','lease_until','updated_at'] FROM social_agent_replies r WHERE r.id=?))::text image"],
  ['work_social_source_rows', 'SELECT source_kind kind,source_id id FROM social_post_sources s JOIN social_posts p ON p.id=s.post_id WHERE p.id=? AND p.company_id=? ORDER BY s.ordinal'],
  ['social_agent_reply_read', 'SELECT * FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=?'],
  ['social_agent_comment_identity', "SELECT id FROM social_comments WHERE id=? AND post_id=? AND state='published'"],
] as const;

const OWNER_GUARDS = [
  ['social_home_team_audience_guard', 'EXISTS(SELECT 1 FROM messaging_teams t JOIN messaging_team_members m ON m.team_id=t.id WHERE t.id=? AND t.company_id=? AND NOT t.organization_managed AND m.user_id=?)'],
  ['social_home_draft_version_guard', 'EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND version=? AND published_post_id IS NULL)'],
  ['messaging_team_owner_guard', 'EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=?)'],
  ['messaging_team_owner_version_guard', 'EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=? AND version=?)'],
  ['messaging_room_owner_version_guard', 'EXISTS(SELECT 1 FROM messaging_rooms WHERE id=? AND company_id=? AND owner_id=? AND version=?)'],
  ['messaging_file_guard', 'EXISTS(SELECT 1 FROM messaging_files WHERE id=? AND room_id=? AND created_by=? AND message_id IS NULL)'],
] as const;

describe('Collaboration native owner-read family 2', () => {
  beforeEach(() => {
    process.env.ERPX_NATIVE_COLLABORATION_CONFIG = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44991',
      timeoutMs: 1000,
    });
    process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:44991', timeoutMs: 1000 });
  });
  afterEach(() => {
    delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
    delete process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG;
    vi.unstubAllGlobals();
  });

  it('registers every retired read and guard byte for byte', () => {
    for (const [kind, sql] of [...OWNER_READS, ...OWNER_GUARDS]) {
      expect(plannerSql(kind)).toBe(sql);
      expect(sql).not.toMatch(/INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|FOR\s+UPDATE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('sends only a closed kind and ordered values, then executes the plan through the platform helpers', async () => {
    const bodies: Array<Record<string, unknown>> = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { kind?: string; valuesJson?: string };
      bodies.push(body as Record<string, unknown>);
      const sql = body.kind === 'social_home_comment' ? OWNER_READS[5][1] : OWNER_READS[4][1];
      return new Response(JSON.stringify({ data: { sql, values: JSON.parse(body.valuesJson ?? '[]') } }), { status: 200 });
    }));
    const plan = await nativeOwnerReadPlan('company-1', 'social_home_revisions', ['post-1']);
    expect(plan).toEqual({ sql: OWNER_READS[4][1], values: ['post-1'] });
    expect(bodies[0]).toMatchObject({ kind: 'social_home_revisions', valuesJson: '["post-1"]' });
    expect(JSON.stringify(bodies[0])).not.toContain('SELECT');

    const calls: string[] = [];
    const db = {
      prepare(sql: string) {
        calls.push(sql);
        return {
          bind(...values: unknown[]) {
            calls.push(JSON.stringify(values));
            return {
              async all() { return { results: [{ id: 'post-1' }], success: true, meta: { changes: 0, duration: 0 } }; },
              async first() { return { id: 'post-1' }; },
            };
          },
        };
      },
    } as unknown as SqlDatabase;
    expect((await nativeOwnerReadAll(db, 'company-1', 'social_home_revisions', ['post-1'])).results).toEqual([{ id: 'post-1' }]);
    expect(await nativeOwnerReadFirst(db, 'company-1', 'social_home_comment', ['comment-1', 'post-1'])).toEqual({ id: 'post-1' });
    expect(calls).toEqual([OWNER_READS[4][1], '["post-1"]', OWNER_READS[5][1], '["comment-1","post-1"]']);
  });

  it('plans a caller-unit guard before running the unchanged workflow assertion on that unit', async () => {
    const urls: string[] = [];
    const bodies: Array<Record<string, unknown>> = [];
    vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
      urls.push(String(url));
      const body = JSON.parse(String(init.body)) as Record<string, unknown>;
      bodies.push(body);
      return String(url).includes('/collaboration/notification-statement')
        ? new Response(JSON.stringify({ data: { sql: OWNER_GUARDS[1][1], values: ['draft-1', 'user-1', 3] } }), { status: 200 })
        : new Response(JSON.stringify({ data: { sql: 'SELECT 1', values: [], changes: 1 } }), { status: 200 });
    }));
    const calls: string[] = [];
    const db = {
      prepare(sql: string) {
        calls.push(sql);
        return { bind() { return { async run() { return { results: [], success: true, meta: { changes: 1, duration: 0 } }; } }; } };
      },
    } as unknown as SqlDatabase;
    const guard = nativeCollaborationGuard(db, 'system', 'social_home_draft_version_guard', 'key-1', 'draft-version', ['draft-1', 'user-1', 3]);
    expect((guard as unknown as { __nativeGuard: boolean }).__nativeGuard).toBe(true);
    await guard.withContext({ db, companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', key: 'key-1', now: 1 }).run();
    expect(urls[0]).toContain('/companies/company-1/collaboration/notification-statement');
    expect(bodies[0]).toMatchObject({ kind: 'social_home_draft_version_guard', valuesJson: '["draft-1","user-1",3]' });
    expect(urls[1]).toContain('/companies/company-1/workflow/wave3-command');
    expect(bodies[1]).toMatchObject({ kind: 'wf_native_command_assertions_3' });
    expect(calls).toEqual(['SELECT 1']);
  });

  it('leaves dynamic purchase/scope fragments in TypeScript and locks in the owner registry', () => {
  // The caller-unit locks moved to the owner registry; the purchase witness
  // keeps its dynamic scope fragments, while the Social home published-post
  // reads splice theirs inside the owner registry.
  expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
  expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
  expect(src('social-home.ts')).not.toContain('${purchase.prefix}${socialPostIdHead');
  expect(src('social-agent.ts')).not.toMatch(/pg_advisory/);
  expect(src('social-agent.ts')).toContain("nativeCollaborationLock(db,'system',COLLABORATION_LOCK_SOCIAL_QUOTA,[value])");
  expect(planner).toContain('"social_home_feed_ids"');
  });

  it('fam20 guard-only social-home adapter carries no fragment fetch or literal AND glue', () => {
  const home = src('social-home.ts');
  expect(home).not.toContain('nativeInboxSqlFragment(');
  expect(home).not.toContain("' AND '");
  });

  it('deletes the retired SQL from the five prioritized adapters', () => {
    const home = src('social-home.ts');
    expect(home).not.toContain('FROM messaging_teams t WHERE t.company_id=? AND NOT t.organization_managed\n      AND');
    expect(home).not.toContain('FROM social_post_drafts WHERE id=? AND comment_parent_post_id IS NOT NULL');
    expect(home).not.toContain('FROM social_post_drafts WHERE id=? AND rich_content_json IS NOT NULL');
    expect(home).not.toContain("${socialPostDraftById('*')} AND author_id=?");
    expect(home).not.toContain('SELECT prior_version,action,body,created_at FROM social_post_revisions');
    expect(home).not.toContain('SELECT author_id,author_kind,state,version,rich_content_json,mentions_json');

    expect(purchases).not.toContain('commandReceiptById');
    expect(purchases).not.toContain('socialAiPhaseImageSql');
    expect(purchases).not.toContain('draftPostSql');

    const messaging = src('messaging.ts');
    expect(messaging).not.toContain('messagingOwnerGuard("messaging_teams"');
    expect(messaging).not.toContain('EXISTS(SELECT 1 FROM messaging_files WHERE id=?');

    const draftPolicy = src('work-social-draft-policy.ts');
    expect(draftPolicy).not.toContain('const sourceSql=');
    expect(draftPolicy).not.toContain('database.prepare(sourceSql)');

    const agent = src('social-agent.ts');
    expect(agent).not.toContain("db.prepare(socialAgentReplyById('*'))");
    expect(agent).not.toContain('db.prepare(publishedCommentByIdSql).bind(owner_id, post_id).first()');
  });
});

describe('Collaboration native read family 4', () => {
  const kinds = [
    'work_social_target_post',
    'work_social_target_draft',
    'work_social_target_story',
    'work_social_audience_by_draft_read',
    'work_social_published_replay_read',
    'work_social_handover_author_guard',
    'work_social_ai_reply_lease_guard',
    'work_social_agent_reply_lease_identity',
    'work_social_agent_reply_lease_state_guard',
    'work_social_system_post',
    'work_social_typed_handover_post',
    'social_agent_failed_reply_guard',
    'social_agent_current_lease_guard',
    'attachment_social_post_version_guard',
    'attachment_social_draft_version_guard',
    'attachment_messaging_room_version_guard',
    'operations_handover_draft_read',
  ] as const;

  it('registers every retired read and guard on the native planner', () => {
    for (const kind of kinds) expect(planner).toContain(`"${kind}" =>`);
    expect(plannerSql('work_social_target_post')).toBe('SELECT to_jsonb(row)::text image FROM social_posts row WHERE id=? AND company_id=?');
    expect(plannerSql('work_social_agent_reply_lease_state_guard')).toBe("SELECT 1 FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=? AND post_id=? AND lease_token=? AND actor_json=? AND owner_type=? AND owner_id=? AND state=? AND (? IN ('reserve','images') OR lease_until=0) AND (?='failure' OR state='completed' OR lease_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)");
    expect(plannerSql('operations_handover_draft_read')).toBe('SELECT body,participants_json,sources_json,published_post_id FROM social_post_drafts\n    WHERE id=? AND company_id=? AND author_id=?');
  });

  it('executes reads and guards through the caller-unit platform helpers', () => {
    expect(purchases).toContain("nativeOwnerReadFirst<string>(database,actor.companyId,kind,[command.id,actor.companyId],'image')");
    expect(purchases).toContain("nativeOwnerReadAll<{id:string}>(database,actor.companyId,'work_social_audience_by_post',[command.id,actor.companyId])");
    expect(purchases).toContain("nativeOwnerReadAll<{id:string}>(database,actor.companyId,'work_social_audience_by_draft_read',[command.id,actor.companyId,command.id,actor.companyId])");
    expect(purchases).toContain("'work_social_published_replay_read',[command.id,actor.companyId,actor.userId]");
    expect(purchases).toContain("'work_social_handover_author_guard',[command.id,actor.companyId,actor.userId]");
    expect(purchases).toContain("'work_social_ai_reply_lease_guard',[phase.reply.id,actor.companyId,actor.userId,phase.postId");
    expect(purchases).toContain("'work_social_agent_reply_lease_identity',[phase.reply.id,actor.companyId,actor.userId,phase.postId");
    expect(purchases).toContain("'work_social_agent_reply_lease_state_guard',[phase.reply.id,actor.companyId,actor.userId,phase.postId");
    expect(src('social-agent.ts')).toContain("nativeCollaborationGuard(db, 'system', 'social_agent_failed_reply_guard', key, value, [id])");
    expect(src('social-agent.ts')).toContain("nativeCollaborationGuard(db, 'system', 'social_agent_current_lease_guard', usageId, value, [id, lease_token, finish])");
    expect(src('work-social-draft-policy.ts')).toContain("nativeOwnerReadFirst(database,actor.companyId,'work_social_typed_handover_post',[command.id,actor.companyId])");
    expect(src('work-social-draft-policy.ts')).toContain("nativeOwnerReadFirst(database,actor.companyId,'work_social_system_post',[command.id,actor.companyId])");
    expect(src('attachments-portal-facts.ts')).toContain("nativeCollaborationGuard(db,'system','attachment_social_post_version_guard'");
    expect(src('attachments-service-facts.ts')).toContain('"social_draft": "attachment_social_draft_version_guard"');
    expect(src('attachments-service-facts.ts')).toContain('"messaging_room": "attachment_messaging_room_version_guard"');
    expect(src('operations-handover-facts.ts')).not.toContain('operations_handover_draft_read');
  });

  it('deletes the retired statements from the prioritized adapters', () => {
    expect(purchases).not.toContain("socialTargetImage(table,'to_jsonb(row)::text image','row')");
    expect(purchases).not.toContain("socialPostByIdGuard('author_id=?')");
    expect(purchases).not.toContain('socialAgentReplyLeaseIdentity("');
    expect(src('social-agent.ts')).not.toContain('socialAgentReplyStateGuard("');
    expect(src('work-social-draft-policy.ts')).not.toContain('socialPostByIdGuard(');
    expect(src('attachments-portal-facts.ts')).not.toContain('attachmentVersionGuard(');
    expect(src('attachments-service-facts.ts')).not.toContain('attachmentVersionGuard(');
    expect(src('operations-handover-facts.ts')).not.toContain("socialPostDraftById('body,participants_json");
  });

  it('moves variable IN lists to owner jsonb kinds and keeps purchase/scope fragments', () => {
  const home = src('social-home.ts');
  // Variable id lists are one owner-planned jsonb bind now, so the adapter
  // sends the list instead of composing one placeholder per id.
  expect(home).not.toContain('post_id IN (${allowed.map(() =>');
  expect(home).toContain("nativeOwnerReadAll<CommentRow>(db, 'system', 'social_home_comments_by_posts', [JSON.stringify(allowed), commentLimit])");
  expect(planner).toContain('"social_home_comments_by_posts" =>');
  expect(home).not.toContain('${purchase.prefix}${socialPostIdHead');
  expect(home).not.toContain('${sourceAccessSql("p", "?::text")}');
  expect(home).toContain("nativeOwnerReadAll<{");
  expect(planner).toContain('"social_home_feed_ids"');
  expect(src('messaging.ts')).not.toContain('id IN (${files.map(() => "?").join(",")})');
  expect(planner).toContain('"messaging_unbound_files" =>');
  expect(src('messaging.ts')).toContain("nativeOwnerReadFirst<MessagingTeam>(db, companyId, 'messaging_team_read', [id, companyId, userId, userId2])");
  expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
  expect(purchases).toContain("'work_social_unclaimable_pick'");
  expect(purchases).not.toContain('requestedSourcesSelect(');
  expect(purchases).toContain('sourceAccessSql');
  });
});

describe('nativeCollaborationCommit guard flush on the caller unit', () => {
  const actor = {
    userId: 'user-1',
    assignmentId: 'assignment-1',
    role: 'member',
    companyId: 'company-1',
    branchId: null,
    departmentId: null,
  } as unknown as Parameters<typeof nativeCollaborationCommit>[1];
  const effects = (values: unknown[]) => values as unknown as SqlStatement[];
  const asDb = (value: ReturnType<typeof guardFx.db>) => value as unknown as SqlDatabase;

  beforeEach(() => {
    guardFx.state.order.length = 0;
    guardFx.state.nativeCalls.length = 0;
    guardFx.state.failLabel = null;
    guardFx.state.failError = null;
  });

  it('runs lazy and marker guards on the caller unit in order, batching real statements between them', async () => {
    const caller = guardFx.db('caller');
    const write = { __collabWrite: true, __nativeWrite: true, kind: 'social_home_draft_prepare', values: ['draft-1'] };
    const result = await nativeCollaborationCommit(
      asDb(caller), actor, 'guard-flush-key-1', 'social.draft.save', { body: 'hi' }, 'draft-1', 1, { id: 'draft-1' },
      effects([caller.prepare('sql-1'), guardFx.lazy(caller, 'repo-lazy'), write]),
    );
    expect(result).toEqual({ id: 'draft-1' });
    expect(guardFx.state.order).toEqual([
      'lazy:work-context-lazy@caller',
      'lazy:iam-lazy@caller',
      'marker:assignment-marker@caller',
      'batch:caller:sql-1',
      'lazy:repo-lazy@caller',
      'native:social_home_draft_prepare',
      'clear-assertions',
    ]);
    expect(guardFx.state.nativeCalls).toEqual([{ kind: 'social_home_draft_prepare', values: ['draft-1'] }]);
  });

  it('resolves thenable effects and gives marker guards the caller database through withContext', async () => {
    const caller = guardFx.db('caller');
    await nativeCollaborationCommit(
      asDb(caller), actor, 'guard-flush-key-1', 'social.draft.save', { body: 'hi' }, 'draft-1', 1, { id: 'draft-1' },
      effects([
        Promise.resolve(guardFx.lazy(caller, 'thenable-lazy')),
        // Marker guard without the owner-write flag, so the commit keeps it
        // in the guard family (where withContext receives the caller db).
        { ...guardFx.marker('foreign-marker'), __collabWrite: false },
      ]),
    );
    expect(guardFx.state.order).toEqual([
      'lazy:work-context-lazy@caller',
      'lazy:iam-lazy@caller',
      'marker:assignment-marker@caller',
      'lazy:thenable-lazy@caller',
      'marker:foreign-marker@caller',
      'native:collab_ledger_noop',
      'clear-assertions',
    ]);
  });

  it('still refuses a real statement prepared on another database and never reaches the native command', async () => {
    const caller = guardFx.db('caller');
    const foreign = guardFx.db('foreign');
    await expect(nativeCollaborationCommit(
      asDb(caller), actor, 'guard-flush-key-1', 'social.draft.save', { body: 'hi' }, 'draft-1', 1, { id: 'draft-1' },
      effects([foreign.prepare('foreign-sql'), guardFx.lazy(caller, 'after-foreign')]),
    )).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    // Only the commit's own prepended guards ran; the foreign statement
    // refused at batch time and the guard after it never ran.
    expect(guardFx.state.order).toEqual([
      'lazy:work-context-lazy@caller',
      'lazy:iam-lazy@caller',
      'marker:assignment-marker@caller',
    ]);

    await expect(nativeCollaborationCommit(
      asDb(caller), actor, 'guard-flush-key-2', 'social.draft.save', { body: 'hi' }, 'draft-1', 1, { id: 'draft-1' },
      effects([foreign.prepare('foreign-sql'), { __collabWrite: true, __nativeWrite: true, kind: 'social_home_draft_prepare', values: ['draft-1'] }]),
    )).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(guardFx.state.nativeCalls).toEqual([]);
    expect(guardFx.state.order).not.toContain('clear-assertions');
  });

  it('keeps the retained failure mapping: financial guard failures map, other failures propagate unchanged', async () => {
    const caller = guardFx.db('caller');
    guardFx.state.failLabel = 'repo-lazy';
    guardFx.state.failError = new Error('PERIOD_CLOSED');
    await expect(nativeCollaborationCommit(
      asDb(caller), actor, 'guard-flush-key-3', 'social.draft.save', { body: 'hi' }, 'draft-1', 1, { id: 'draft-1' },
      effects([guardFx.lazy(caller, 'repo-lazy')]),
    )).rejects.toMatchObject({ status: 409, code: 'PERIOD_CLOSED' });
    expect(guardFx.state.nativeCalls).toEqual([]);

    guardFx.state.order.length = 0;
    guardFx.state.failError = new Error('BOOM_UNMAPPED');
    await expect(nativeCollaborationCommit(
      asDb(caller), actor, 'guard-flush-key-4', 'social.draft.save', { body: 'hi' }, 'draft-1', 1, { id: 'draft-1' },
      effects([guardFx.lazy(caller, 'repo-lazy')]),
    )).rejects.toThrow('BOOM_UNMAPPED');
    expect(guardFx.state.nativeCalls).toEqual([]);
  });
});
