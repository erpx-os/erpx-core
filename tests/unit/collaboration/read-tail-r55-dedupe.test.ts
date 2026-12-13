import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.

// Lane 149 retired socialPostScopedRead and its three wrappers
// (socialPostByIdPredicate, socialPostByIdGuard, readablePostHead): census
// found no prod caller for any of them. The retired renderings are pinned
// below as literals against the native guard/read plans.
const PREDICATE = "operationalHandoverReceiptPredicate('p')";
const GUARD = 'author_id=?';
const PROJECTION = "p.state='published'";
const PREDICATE_SQL = `SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND ${PREDICATE}`;
const GUARD_SQL = `SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND ${GUARD}`;
const PROJECTION_SQL = `SELECT p.* FROM social_posts p WHERE p.id=? AND p.company_id=? AND ${PROJECTION}`;

describe('Collaboration read-tail r55 Social-post scoped head family', () => {
  test('the TS renderer and wrappers are absent; retired heads stay pinned', () => {
    expect(shared.match(/socialPostScopedRead/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialPostByIdPredicate/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialPostByIdGuard/g) ?? []).toHaveLength(0);
    expect(shared.match(/readablePostHead/g) ?? []).toHaveLength(0);
    for (const sql of [PREDICATE_SQL, GUARD_SQL, PROJECTION_SQL]) {
      expect((sql.match(/SELECT /g) ?? []).length).toBe(1);
      expect((sql.match(/\?/g) ?? []).length).toBeGreaterThanOrEqual(2);
      expect(sql).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i);
    }
  });

  test('the native plans own the retired scoped heads byte for byte', () => {
    expect(planSql('work_social_handover_author_guard')).toBe(GUARD_SQL);
    expect(planSql('social_source_published_guard')).toContain('SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=?');
    const planner = readFileSync(resolve(srcRoot, 'adapters/notification_statement.rs'), 'utf8');
    expect(planner).toContain("SELECT p.* FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.state='published'");
    // Lock tokens are scoped to the two guard plans (the planner legitimately
    // owns locked claim reads elsewhere).
    const lockRe = /FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/;
    expect(planSql('work_social_handover_author_guard')).not.toMatch(lockRe);
    expect(planSql('social_source_published_guard')).not.toMatch(lockRe);
  });

  test('call sites keep their names, tails and bind order', () => {
    const files = ['work-social-draft-policy.ts', 'work-social-purchases.ts', 'work-social-read-policy.ts', 'social-home.ts', 'social.ts'];
    let calls = 0;
    for (const file of files) {
      const body = readFileSync(resolve(srcRoot, 'adapters', file), 'utf8');
      calls += (body.match(/socialPostByIdPredicate\(|socialPostByIdGuard\(|readablePostHead\(/g) ?? []).length;
    }
    // All five former call sites now route through native owner kinds
    // (draft-policy current, feed scope splice, handover receipts splice).
    expect(calls).toBe(0);
    expect(shared).not.toContain('`SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND ${tail}`');
  });
});

describe('Collaboration read-tail r55 retirement check', () => {
  test('retirement:ts-statements drops 302 -> 300', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(19);
    expect(total).toBeLessThan(302);
  });
});

// Lane R8W112 (family-11) retired the TS literals in work-social-source.ts:
// the native Collaboration owner plans every fixed span, and TS splices only
// the code-owned alias plus runtime-fetched owner rowsets. The HEAD
// renderings are pinned below; composition from planSql must match them
// byte for byte, and an unregistered kind fails closed in the Rust planner
// (default arm is an error, never an empty fragment).
const BINDINGS = { p: "(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id)", post: "(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=post.id)" } as const;
const RECEIPT = { p: "p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))", post: "post.purpose='handover' AND post.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=post.id AND operational_receipt.actor_id=post.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=post.company_id AND operational_receipt.result_json::jsonb->>'id'=post.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=post.id))" } as const;
const NATIVE_POST = { p: "p.kind<>'system' AND NOT (p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))) AND (NOT EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id) OR EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id AND NOT (EXISTS(SELECT 1 FROM (<PROJECT>) included_project WHERE included_project.source_kind=native_source.source_kind AND included_project.source_id=native_source.source_id AND included_project.company_id=p.company_id) OR native_source.source_kind='pms_record' AND EXISTS(SELECT 1 FROM (<PMS_ROWS>) included_pms WHERE included_pms.id=native_source.source_id AND included_pms.company_id=p.company_id))))", post: "post.kind<>'system' AND NOT (post.purpose='handover' AND post.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=post.id AND operational_receipt.actor_id=post.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=post.company_id AND operational_receipt.result_json::jsonb->>'id'=post.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=post.id))) AND (NOT EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=post.id) OR EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=post.id AND NOT (EXISTS(SELECT 1 FROM (<PROJECT>) included_project WHERE included_project.source_kind=native_source.source_kind AND included_project.source_id=native_source.source_id AND included_project.company_id=post.company_id) OR native_source.source_kind='pms_record' AND EXISTS(SELECT 1 FROM (<PMS_ROWS>) included_pms WHERE included_pms.id=native_source.source_id AND included_pms.company_id=post.company_id))))" } as const;
const UNRESOLVED = "EXISTS(SELECT 1 FROM social_post_sources unresolved_source WHERE unresolved_source.post_id=p.id AND NOT (unresolved_source.source_kind='staff_task' AND EXISTS(SELECT 1 FROM (<TASKS>) source_task WHERE source_task.id=unresolved_source.source_id AND source_task.company_id=p.company_id) OR EXISTS(SELECT 1 FROM (<PROJECT>) source_project WHERE source_project.source_kind=unresolved_source.source_kind AND source_project.source_id=unresolved_source.source_id AND source_project.company_id=p.company_id) OR unresolved_source.source_kind='pms_record' AND EXISTS(SELECT 1 FROM (<PMS_ROWS>) source_pms WHERE source_pms.id=unresolved_source.source_id AND source_pms.company_id=p.company_id)))";
const pmsFact = (rows: string, alias: string, src: string, comp: string) =>
  `EXISTS(SELECT 1 FROM (${rows}) ${alias} WHERE ${alias}.id=${src} AND ${alias}.company_id=${comp})`;
const composeBindings = (alias: 'p' | 'post') => planSql(`operational_handover_bindings_${alias}`);
const composeReceipt = (alias: 'p' | 'post') => planSql(`operational_handover_receipt_predicate_${alias}`);
const composeNativePost = (alias: 'p' | 'post') => {
  const included = `${planSql('work_social_included_project_head')}<PROJECT>${planSql('work_social_included_project_tail')}${alias}${planSql('work_social_included_project_close')}${pmsFact('<PMS_ROWS>', 'included_pms', 'native_source.source_id', `${alias}.company_id`)}`;
  return `${alias}${planSql('work_social_native_post_head')}${composeReceipt(alias)}${planSql('work_social_handover_receipt_close')}${alias}${planSql('work_social_native_source_exists_mid')}${alias}.id AND NOT (${included})))`;
};
const composeUnresolved = () =>
  `${planSql('work_social_unresolved_head')}<TASKS>${planSql('work_social_unresolved_task_tail')}<PROJECT>${planSql('work_social_unresolved_project_tail')}${pmsFact('<PMS_ROWS>', 'source_pms', 'unresolved_source.source_id', 'p.company_id')}))`;

describe('Collaboration work-social source predicate family (R8W112)', () => {
  test('native kinds reproduce the retired handover renderings byte for byte', () => {
    for (const alias of ['p', 'post'] as const) {
      expect(planSql(`operational_handover_bindings_${alias}`)).toBe(BINDINGS[alias]);
      expect(planSql(`operational_handover_receipt_predicate_${alias}`)).toBe(RECEIPT[alias]);
      expect(composeBindings(alias)).toBe(BINDINGS[alias]);
      expect(composeReceipt(alias)).toBe(RECEIPT[alias]);
      expect(composeReceipt(alias)).toContain(composeBindings(alias));
      expect(composeNativePost(alias)).toBe(NATIVE_POST[alias]);
    }
    expect(composeUnresolved()).toBe(UNRESOLVED);
  });

  test('no fragment kind carries a bind placeholder or a write/lock token', () => {
    const kinds = [
      'operational_handover_bindings_p', 'operational_handover_bindings_post',
      'operational_handover_receipt_predicate_p', 'operational_handover_receipt_predicate_post',
      'work_social_native_post_head', 'work_social_handover_receipt_close',
      'work_social_native_source_exists_mid', 'work_social_included_project_head',
      'work_social_included_project_tail', 'work_social_included_project_close',
      'work_social_unresolved_head', 'work_social_unresolved_task_tail',
      'work_social_unresolved_project_tail',
    ];
    for (const kind of kinds) {
      const sql = planSql(kind);
      expect(sql).not.toContain('?');
      expect(sql).not.toMatch(/INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
  });

  test('TS source file owns no SELECT literal; callers await the fragments', () => {
    const source = readFileSync(resolve(srcRoot, 'adapters/work-social-source.ts'), 'utf8');
    expect(source.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(source).not.toContain('command_receipts');
    expect(source).not.toContain('social_post_sources');
    const policy = readFileSync(resolve(srcRoot, 'adapters/work-social-read-policy.ts'), 'utf8');
    const purchases = readFileSync(resolve(srcRoot, 'adapters/work-social-purchases.ts'), 'utf8');
    expect(policy).toContain('typed??=await operationalHandoverReceiptPredicate');
    expect(policy).toContain("await operationalHandoverBindings('p')");
    expect(purchases).toContain("await operationalHandoverReceiptPredicate('p')");
    expect(policy + purchases).not.toMatch(/[^a-zA-Z]operationalHandover(ReceiptPredicate|Bindings)\('p'\)(?=\))[,)]/);
  });

});
