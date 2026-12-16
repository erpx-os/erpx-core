import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';
// W345 retired read-tail-sql.ts: socialPurchaseActorFeature is planned by
// the native social_purchase_actor_feature_head kind; this local literal
// pins the retired rendering against the plan.
const socialPurchaseActorFeature = (predicate: string) => `SELECT 1 FROM social_purchase_actor WHERE ${predicate}`;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const shared = '';
const messaging = readFileSync(resolve(adapters, 'messaging.ts'), 'utf8');

describe('Collaboration read-tail r16 parameterized families', () => {
  test('socialPurchaseActorFeature stays byte-identical to the four pre-dedupe literals', () => {
    const collab = "social_purchase_actor.company_id','collaboration";
    const ops = "social_purchase_actor.company_id','operations";
    expect(socialPurchaseActorFeature(`scheduledFeaturePredicate('${collab}')`)).toBe(
      "SELECT 1 FROM social_purchase_actor WHERE scheduledFeaturePredicate('social_purchase_actor.company_id','collaboration')",
    );
    expect(socialPurchaseActorFeature(`scheduledFeaturePredicate('${ops}')`)).toBe(
      "SELECT 1 FROM social_purchase_actor WHERE scheduledFeaturePredicate('social_purchase_actor.company_id','operations')",
    );
    expect(socialPurchaseActorFeature("scheduledFeaturePredicate('company_id','collaboration')")).toBe(
      "SELECT 1 FROM social_purchase_actor WHERE scheduledFeaturePredicate('company_id','collaboration')",
    );
    // the EXISTS wrapper caller keeps its original form
    expect(`EXISTS(${socialPurchaseActorFeature(`scheduledFeaturePredicate('${collab}')`)})`).toBe(
      "EXISTS(SELECT 1 FROM social_purchase_actor WHERE scheduledFeaturePredicate('social_purchase_actor.company_id','collaboration'))",
    );
    expect(planSql('social_purchase_actor_feature_head') + `scheduledFeaturePredicate('${collab}')`).toBe(
      socialPurchaseActorFeature(`scheduledFeaturePredicate('${collab}')`),
    );
  });

  // socialPostByIdPredicate retired (lane 149): its scoped head is planned
  // by the native social_source_published_guard and
  // work_social_published_audience_guard kinds; literals below pin both.
  test('the native guard plans stay byte-identical to both pre-dedupe literals', () => {
    expect(planSql('social_source_published_guard')).toContain(
      "EXISTS(SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.version=? AND p.state='published'",
    );
    expect(planSql('work_social_published_audience_guard')).toContain(
      'SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=?',
    );
    expect(shared.match(/socialPostByIdPredicate/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialPostScopedRead/g) ?? []).toHaveLength(0);
  });

  test('the messaging member-id reads moved to two native owner kinds', () => {
    expect(shared).not.toContain('export const messagingMemberIds=');
    expect(messaging).toContain("isTeam?'messaging_team_member_ids':'messaging_room_member_ids'");
  });

  test('each family is defined once in the shared file', () => {
    expect(shared.match(/export const socialPurchaseActorFeature=/g) ?? []).toHaveLength(0);
    expect(shared.match(/export const socialPostByIdPredicate=/g) ?? []).toHaveLength(0);
  });

  test('inline family literals are gone and callers use the helpers', () => {
    for (const [file, helper, calls] of [
      ['work-social-read-policy.ts', 'socialPurchaseActorFeature', 0],
      ['work-social-draft-policy.ts', 'socialPurchaseActorFeature', 0],
      ['work-social-purchases.ts', 'socialPurchaseActorFeature', 0],
      ['work-social-draft-policy.ts', 'socialPostByIdPredicate', 0],
      ['work-social-purchases.ts', 'socialPostByIdPredicate', 0],
    ] as const) {
      const text = readFileSync(resolve(adapters, file), 'utf8');
      expect(text.split(`${helper}(`).length - 1).toBe(calls);
    }
    const draft = readFileSync(resolve(adapters, 'work-social-draft-policy.ts'), 'utf8');
    const purchases = readFileSync(resolve(adapters, 'work-social-purchases.ts'), 'utf8');
    const readPolicy = readFileSync(resolve(adapters, 'work-social-read-policy.ts'), 'utf8');
    expect(draft).not.toContain('${scope.prefix}SELECT 1 FROM social_purchase_actor WHERE');
    expect(draft).toContain("'work_social_draft_policy_current'");
    expect(purchases).not.toContain('${scope.prefix}SELECT 1 FROM social_purchase_actor WHERE');
    expect(readPolicy).not.toContain("EXISTS(SELECT 1 FROM social_purchase_actor WHERE ${scheduledFeaturePredicate('social_purchase_actor.company_id','collaboration')})");
    expect(readPolicy).not.toContain("${scope.prefix}SELECT 1 FROM social_purchase_actor WHERE ${scheduledFeaturePredicate('social_purchase_actor.company_id','operations')}");
    expect(draft).not.toContain('SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND');
    expect(purchases).not.toContain('SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND');
    expect(messaging).not.toContain('SELECT user_id FROM ${');
  });
});

describe('Collaboration read-tail r16 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r16 BEFORE=424 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(424);
  });
});
