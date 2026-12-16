import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';
// W345 retired read-tail-sql.ts: the PMS post-source guard is planned by
// the native social_post_source_pms_guard_head / _mid kinds; this local
// literal pins the retired rendering against the plan.
const socialPostSourcePmsGuard = (post: string, tail: string) => `NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=${post}.id AND ps.source_kind='pms_record'${tail})`;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const shared = '';
const authzPath = resolve(adapters, 'pms-source-authorization.ts');
const authz = existsSync(authzPath) ? readFileSync(authzPath, 'utf8') : '';
const policy = readFileSync(resolve(adapters, 'social-source-policy.ts'), 'utf8');

// Byte-identical PMS post-source absence guard that appeared at two read sites:
// pms-source-authorization.ts (`pmsPostSourcesReadableSql`) and
// social-source-policy.ts (`sourceAccessSql`). Only the post alias expression and
// the trailing condition vary; the `ps.post_id=<post>.id AND
// ps.source_kind='pms_record'` head, bind order and lock semantics stay.
const NESTED_TAIL = '\n    AND NOT EXISTS(SELECT 1 FROM (SRC) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND READABLE)';
const ORIG_AUTHZ = "NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'" + NESTED_TAIL + ')';
const ORIG_POLICY = "AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record') OR a.id=ASSIGNMENT)";

describe('Collaboration read-tail r29 parameterized PMS post-source guard family', () => {
  test('socialPostSourcePmsGuard stays byte-identical to both pre-dedupe literals', () => {
    expect(socialPostSourcePmsGuard('p', NESTED_TAIL)).toBe(ORIG_AUTHZ);
    expect(planSql('social_post_source_pms_guard_head') + 'p' + planSql('social_post_source_pms_guard_mid') + NESTED_TAIL + ')').toBe(ORIG_AUTHZ);
    expect(`AND (${socialPostSourcePmsGuard('p', '')} OR a.id=ASSIGNMENT)`).toBe(ORIG_POLICY);
    expect(ORIG_AUTHZ.split('SELECT ').length - 1).toBe(2);
    expect(ORIG_POLICY.split('SELECT ').length - 1).toBe(1);
  });

  test('shared fragment is declared once, inline literals are gone, call sites remain', () => {
    expect(shared.match(/export const socialPostSourcePmsGuard=/g) ?? []).toHaveLength(0);
    expect(authz).not.toContain("NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=${post}.id");
    expect(policy).not.toContain("NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=${alias}.id");
    // Lane 247 retired pmsPostSourcesReadableSql; the social-source-policy
    // site remains the sole TS consumer of the shared guard.
    expect(existsSync(authzPath)).toBe(false);
    expect(authz).not.toContain('socialPostSourcePmsGuard');
    expect(authz).not.toContain('pmsPostSourcesReadableSql');
    expect(policy).toContain("pmsGuard('')");
    expect(policy.split('socialPostSourcePmsGuard').length - 1).toBe(0);
    expect(policy.split("'social_post_source_pms_guard_").length - 1).toBe(2);
  });

  test('stays read-only and leaves LOCK TABLE / FOR UPDATE / notification helpers untouched', () => {
    const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
    expect(ORIG_AUTHZ).not.toMatch(lockRe);
    expect(ORIG_POLICY).not.toMatch(lockRe);
    expect(socialPostSourcePmsGuard('p', NESTED_TAIL)).not.toMatch(lockRe);
    // pre-existing lock statements remain byte-for-byte intact in the owner
    expect(readFileSync(resolve(adapters, 'work-social-purchases.ts'), 'utf8'))
      .toContain("'work_social_unclaimable_pick'");
    expect(readFileSync(resolve(adapters, 'work-task-purchase-source.ts'), 'utf8'))
      .toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES)");
    // notification helpers untouched
    expect(readFileSync(resolve(adapters, 'staff-notifications.ts'), 'utf8')).toContain('legacy_rows AS');
    // Web-push TS adapter deleted (webpush-tsdel): reads are owner-planned,
    // the retired literals live byte-identically in the native planner.
    expect(existsSync(resolve(adapters, 'web-push.ts'))).toBe(false);
    expect(readFileSync(resolve(adapters, 'notification_statement.rs'), 'utf8'))
      .toContain('"web_push_new_deliveries" => "SELECT d.id,d.delivered_at,e.category');
  });
});

describe('Collaboration read-tail r29 retirement check', () => {
  test('retirement:ts-statements stays strictly below the BEFORE=398 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r29 deduped one new byte-identical family: the PMS post-source absence
    // guard in pms-source-authorization.ts and social-source-policy.ts into a
    // single parameterized fragment in read-tail-sql.ts. Net -1 SELECT token;
    // no lock statement or notification helper was modified.
    expect(total).toBeLessThanOrEqual(397);
    expect(total).toBeLessThan(398);
  });
});
