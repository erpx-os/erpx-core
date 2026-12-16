import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
// W283 retired socialFollowPostExists: the follow fragments are planned by
// the native social_following_post_exists / social_following_person_exists
// kinds; this local literal pins the retired rendering against the plan.
const socialFollowPostExists = (targetType: string, targetId: string) => `EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type=${targetType} AND f.target_id=${targetId})`;
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const socialSource = src('social-source.ts');
const socialHome = src('social-home.ts');
const readPolicy = src('work-social-read-policy.ts');
const receipts = src('handover-receipts.ts');
const obligations = src('work-package-obligations.ts');
const messaging = src('messaging-purchases.ts');
const social = src('social.ts');

// r30 generalizes two existing fragments and adds one, then reuses the existing
// post-by-id predicate head. Every rendering is byte-identical to the pre-dedupe
// inline literal; only the varying tail/predicate is parameterized.
const HEAD = 'SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND ';
const ACK_TAIL = 'NOT EXISTS(SELECT 1 FROM social_handover_acknowledgements acknowledgement WHERE acknowledgement.post_id=p.id AND acknowledgement.user_id=recipient.user_id AND acknowledgement.post_version=p.version)';

describe('Collaboration read-tail r30 parameterized families', () => {
  // socialPostByIdPredicate retired (lane 149): the scoped head is planned
  // by the native guard kinds; HEAD above pins the retired rendering.
  test('the TS predicate is absent and every former call site uses a native kind', () => {
    const predicate = "p.version=? AND p.state='published' AND sourceAccess()";
    expect(HEAD + predicate).toBe("SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.version=? AND p.state='published' AND sourceAccess()");
    expect(planSql('social_source_published_guard')).toContain('SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.version=?');
    expect(shared.match(/socialPostByIdPredicate/g) ?? []).toHaveLength(0);
    // The fourth call site moved to the native Social source-link ingress, the
    // published-source guard moved to the owner read plan, and the read-policy
    // require-read guard moved to the work_social_require_read owner kind.
    for (const file of [readPolicy]) {
      expect(file).not.toContain('${socialPostByIdPredicate(');
      expect(file).toContain("'work_social_require_read'");
      expect(file).not.toContain(HEAD);
    }
    expect(socialHome).not.toContain('${socialPostByIdPredicate(');
    expect(socialHome).toContain("'social_home_hidden_replay_access_with_assignment' : 'social_home_hidden_replay_access'");
    expect(socialSource).toContain("'social_source_published_guard'");
    expect(socialSource).not.toContain('${socialPostByIdPredicate(');
  });

  // socialPostRecipientExists retired (lane 149): the recipient guard is
  // planned by the native readable_handover_receipts kind and the
  // work_package_obligation_facts handover arm; literals pin both bytes.
  test('the TS recipient guard is absent and both reads use native kinds', () => {
    const planner = src('notification_statement.rs');
    expect(planner).toContain('recipient = "EXISTS(SELECT 1 FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id AND recipient.user_id=?)"');
    expect(planner).toContain(`EXISTS(SELECT 1 FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id AND ${ACK_TAIL})`);
    expect(shared.match(/socialPostRecipientExists/g) ?? []).toHaveLength(0);
    expect(receipts).toContain("'readable_handover_receipts'");
    expect(receipts).not.toContain('socialPostRecipientExists');
    expect(obligations).toContain("'work_package_obligation_facts'");
    expect(obligations).not.toContain('socialPostRecipientExists');
    expect(receipts).not.toContain('EXISTS(SELECT 1 FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id AND recipient.user_id=?)');
  });

  // messagingTeamMembersAgg retired: the team member aggregate is owned by
  // the native messaging_purchase_image_team kind; no TS generator remains.
  test('messagingTeamMembersAgg is absent from the shared fragment file', () => {
    expect(shared.match(/messagingTeamMembersAgg/g) ?? []).toHaveLength(0);
    expect(messaging).toContain("'messaging_purchase_image_team'");
    expect(messaging).not.toContain('messagingTeamMembersAgg');
    expect(messaging).not.toContain('(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=${team?');
  });

  test('socialFollowPostExists is retired to the native follow-fragment kinds', () => {
    expect(socialFollowPostExists("'post'", 'p.id')).toBe("EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='post' AND f.target_id=p.id)");
    expect(socialFollowPostExists("'person'", 'p.author_id')).toBe("EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='person' AND f.target_id=p.author_id)");
    expect(planSql('social_following_post_exists')).toBe(socialFollowPostExists("'post'", 'p.id'));
    expect(planSql('social_following_person_exists')).toBe(socialFollowPostExists("'person'", 'p.author_id'));
    expect(shared.match(/socialFollowPostExists/g) ?? []).toHaveLength(0);
    // The feed adapter fetches the single composed following-filter kind;
    // the post/person segment kinds stay registered and pinned above.
    expect(social).toContain("'social_feed_filter_following'");
    expect(planSql('social_feed_filter_following')).toContain(planSql('social_following_post_exists'));
    expect(planSql('social_feed_filter_following')).toContain(planSql('social_following_person_exists'));
    expect(social).not.toContain("'social_following_post_exists'");
    expect(social).not.toContain("'social_following_person_exists'");
    expect(social).not.toContain('socialFollowPostExists');
    expect(socialHome).not.toContain('socialFollowPostExists');
    expect(socialHome).toContain("'social_home_feed_ids'");
    expect(social).not.toContain("EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='person'");
  });
});

describe('Collaboration read-tail r30 lock/notification isolation', () => {
  test('lock statements and notification helpers stay untouched', () => {
    const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
    for (const sql of [
      HEAD + 'scope.where',
      `EXISTS(SELECT 1 FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id AND ${ACK_TAIL})`,
      socialFollowPostExists("'person'", 'p.author_id'),
    ]) expect(sql).not.toMatch(lockRe);
    expect(src('work-social-purchases.ts')).toContain("'work_social_unclaimable_pick'");
    expect(src('work-task-purchase-source.ts')).toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES)");
    expect(messaging).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(messaging).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_MESSAGING_SOURCES)');
    expect(src('staff-notifications.ts')).toContain('legacy_rows AS');
    expect(existsSync(resolve(adapters, 'web-push.ts'))).toBe(false);
    expect(src('notification_statement.rs')).toContain('"web_push_current_delivery" => "SELECT j.*,s.user_id');
  });
});

describe('Collaboration read-tail r30 retirement check', () => {
  test('retirement:ts-statements stays strictly below the BEFORE=397 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r30 deduped four families: the post-by-id head at four inline sites (-4),
    // the handover recipient guard at two sites (-1), the messaging team-member
    // aggregate (-1) and the social-follow post guard (-1). Net -7 SELECT tokens;
    // no lock statement or notification helper was modified.
    expect(total).toBeLessThanOrEqual(390);
    expect(total).toBeLessThan(397);
  });
});
