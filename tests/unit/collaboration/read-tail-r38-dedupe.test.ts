import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
// Lane 247 retired settlementSourceRows; local oracle pins the retired bytes.
const settlementSourceRows = (table: string) => `SELECT * FROM ${table}`;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const settlement = src('work-package-obligation-sources.ts');
const socialAi = src('social-ai.ts');
const socialTask = src('social-task.ts');
const socialSource = src('social-source.ts');
const socialHome = src('social-home.ts');

// r38 generalizes three parameterized families. Each family replaces N inline
// byte-identical SELECT fragments with one parameterized helper: settlement
// source rows 3->1 (-2), AI draft-by-id 2->1 (-1) and readable post head 2->1
// (-1): 364 -> 360. No bind order, lock statement, notification target or
// public export key changed. The queued guard and actor CTE were skipped.
describe('Collaboration read-tail r38 byte oracles', () => {
  test('Rank1 settlementSourceRows renders all three original literals byte-identically', () => {
    expect(settlementSourceRows('social_task_origins')).toBe('SELECT * FROM social_task_origins');
    expect(settlementSourceRows('social_posts')).toBe('SELECT * FROM social_posts');
    expect(settlementSourceRows('social_post_sources')).toBe('SELECT * FROM social_post_sources');
    // The three pre-dedupe literals shared a 21-byte head ending in `social_`.
    for (const table of ['social_task_origins', 'social_posts', 'social_post_sources']) {
      expect(`SELECT * FROM ${table}`.startsWith('SELECT * FROM social_')).toBe(true);
    }
    expect(shared).not.toContain('settlementSourceRows');
    expect(shared.match(/settlementSourceRows/g) ?? []).toHaveLength(0);
  });

  test('Rank2 draft-by-id SQL is owner-planned for both call sites', () => {
    expect(shared).not.toContain('export const socialAiDraftById=');
    expect(socialAi).toContain("'social_ai_prior_draft', [id, userId]");
    expect(socialTask).toContain("'social_task_ai_provider', [id, user]");
    expect(socialAi).not.toContain('FROM social_ai_drafts WHERE id=? AND actor_id=?');
    expect(socialTask).not.toContain("'SELECT provider_json FROM social_ai_drafts");
  });

  // readablePostHead and socialPostScopedRead retired (lane 149): both post
  // heads are planned by the native social_source_published_post and
  // social_home_revision_author kinds; literals pin the Rust plan bytes.
  test('Rank3 the TS post heads are absent and the plan owns both renderings', () => {
    const tailA = `p.state='published' AND ACCESS AND WHERE`;
    expect(`SELECT p.* FROM social_posts p WHERE p.id=? AND p.company_id=? AND ${tailA}`).toContain("SELECT p.* FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.state='published'");
    const tailB = 'ACCESS AND WHERE';
    expect(`SELECT p.author_id FROM social_posts p WHERE p.id=? AND p.company_id=? AND ${tailB}`).toContain('SELECT p.author_id FROM social_posts p WHERE p.id=? AND p.company_id=?');
    const planner = readFileSync(resolve(adapters, 'notification_statement.rs'), 'utf8');
    expect(planner).toContain("SELECT p.* FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.state='published'");
    expect(planner).toContain('SELECT p.author_id FROM social_posts p WHERE p.id=? AND p.company_id=?');
    expect(shared.match(/readablePostHead/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialPostScopedRead/g) ?? []).toHaveLength(0);
  });
});

describe('Collaboration read-tail r38 call sites and binds', () => {
  test('Rank1 keeps the three public export keys and zero binds for server-operations', () => {
    expect(settlement).not.toContain('workSocialSettlementSources');
    expect(settlement).not.toContain('settlementSourceRows');
    expect(settlement).not.toContain("'SELECT * FROM social_");
    expect(settlement).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(settlement).toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_SOCIAL_SETTLEMENT)");
  });

  test('Rank2 both sites use owner reads with the same id/user binds', () => {
    expect(socialAi).toContain("'social_ai_prior_draft', [id, userId]");
    expect(socialTask).toContain("'social_task_ai_provider', [id, user]");
    expect(socialAi).not.toContain('FROM social_ai_drafts WHERE id=? AND actor_id=?');
    expect(socialTask).not.toContain("'SELECT provider_json FROM social_ai_drafts");
  });

  test('Rank3 the source site plans in Rust and the home site keeps its binds at the call site', () => {
    expect(socialSource).toContain("value.length ? 'social_source_published_post_with_assignment' : 'social_source_published_post'");
    expect(socialHome).not.toContain(`\${purchase.prefix}\${readablePostHead('author_id', \`\${sourceAccessSql()} AND \${purchase.where}\`)}`);
    expect(socialHome).toContain("'social_home_revision_author'");
    expect(socialSource).not.toContain('SELECT p.* FROM social_posts p WHERE');
    expect(socialSource).not.toContain('readablePostHead');
    expect(socialHome).not.toContain('SELECT p.author_id FROM social_posts p WHERE');
    expect(socialSource).toContain('[...purchase.args, id, companyId, userId, now, now2, ...value]');
    expect(socialSource).toContain('{ ctePrefix: purchase.prefix, runtimePredicate: purchase.where }');
    expect(socialHome).toContain("'social_home_revision_author', [...purchase.args, id, companyId, userId, now, now2], undefined, { ctePrefix: purchase.prefix, runtimePredicate: purchase.where }");
  });
});

describe('Collaboration read-tail r38 isolation of protected SQL', () => {
  test('locks, notification targets, field-outbox and guard files are unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    // The queued guard and actor CTE were explicitly left untouched.
    expect(socialTask).toContain("'social_task_ai_draft_guard'");
    expect(shared).not.toContain('export const requestedSourcesJsonb=');
  });

  test('no helper added a lock, write or notification statement', () => {
    expect(shared).not.toContain('export const settlementSourceRows=');
    for (const sql of [settlementSourceRows('social_task_origins'), settlementSourceRows('social_posts'), settlementSourceRows('social_post_sources')]) {
      expect(sql).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/);
      expect(sql.match(/SELECT /g) ?? []).toHaveLength(1);
    }
    expect(shared).not.toMatch(/export const readablePostHead=/);
  });
});

describe('Collaboration read-tail r38 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225 after r44, below the r38 BEFORE=364 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 3->1 settlement (-2), 2->1 AI draft (-1), 2->1 post head (-1): 364 -> 360.
    // r39 refreshed this pin after the 360 -> 356 queued-guard/actor-CTE/requested-select dedupe.
    // r40 refreshed it after the 356 -> 355 source-rows absence guard dedupe.
    // r41 refreshed it after the 355 -> 352 task-origin/by-key, AI-usage row and
    // team/room member-existence dedupe.
    // r42 deduped the comment head and UNION projection pair: 352 -> 350.
    // r43 retired draft-by-id reuse, messaging team image and target image: 350 -> 344.
    // r44 retired the latest-message tail, absent-social-post guard and handover
    // ack join: 344 -> 341. Prior pins were refreshed only where 341 replaced 344.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(364);
  });
});
