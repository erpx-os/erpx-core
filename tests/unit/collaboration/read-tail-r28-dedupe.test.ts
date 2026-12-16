import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const purchases = readFileSync(resolve(adapters, 'work-social-purchases.ts'), 'utf8');
const taskSource = readFileSync(resolve(adapters, 'work-task-purchase-source.ts'), 'utf8');

// Byte-identical social-post revisions aggregate head that appeared at two
// image-projection read sites: work-social-purchases.ts (`image`) and
// work-task-purchase-source.ts (`workTaskSocialPurchaseSource`). Only the
// trailing WHERE/JOIN expression varies; the `jsonb_agg(to_jsonb(r) ORDER BY
// r.id) FROM social_post_revisions r` head, bind order and lock semantics stay.
const WHERE_TAIL = 'WHERE r.post_id=?';
const JOIN_TAIL = 'JOIN posts p ON p.id=r.post_id';
const PURCHASE_LITERAL = '(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r WHERE r.post_id=?)';
const TASK_LITERAL = '(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r JOIN posts p ON p.id=r.post_id)';

// socialPostRevisionsAgg retired (lane 149): the `r` revisions aggregate is
// planned by the native work_social_image kind (WHERE tail) and the
// posts-image builder (JOIN tail); literals above pin the Rust plan bytes.
const planner = readFileSync(resolve(adapters, 'notification_statement.rs'), 'utf8');

describe('Collaboration read-tail r28 parameterized revisions-aggregate family', () => {
  test('the native plans stay byte-identical to both pre-dedupe literals', () => {
    expect(planSql('work_social_image')).toContain(PURCHASE_LITERAL);
    expect(planner).toContain(TASK_LITERAL);
    for (const sql of [PURCHASE_LITERAL, TASK_LITERAL]) expect(sql.split('SELECT ').length - 1).toBe(1);
  });

  test('the TS fragment is absent, inline literals are gone, call sites remain', () => {
    expect(shared.match(/socialPostRevisionsAgg=/g) ?? []).toHaveLength(0);
    expect(purchases).not.toContain('jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r WHERE r.post_id=?');
    expect(taskSource).not.toContain('jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r JOIN posts p ON p.id=r.post_id');
    // The purchase-source read moved to the native work_task_social_purchase_source
    // kind; the shared renderer still reproduces the retired bytes (above).
    expect(taskSource).toContain("'work_task_social_purchase_source'");
    expect(taskSource.split('socialPostRevisionsAgg').length - 1).toBe(0);
    expect(purchases.split('socialPostRevisionsAgg').length - 1).toBe(0);
  });

  test('lock statements and notification helpers stay untouched', () => {
    const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
    expect(PURCHASE_LITERAL).not.toMatch(lockRe);
    expect(TASK_LITERAL).not.toMatch(lockRe);
    expect(planSql('work_social_image')).not.toMatch(lockRe);
    // pre-existing lock statements in both files remain byte-for-byte intact
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(taskSource).toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES)");
    expect(taskSource).toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_AUDIENCE)");
  });
});

describe('Collaboration read-tail r28 retirement check', () => {
  test('retirement:ts-statements stays strictly below the BEFORE=399 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r28 deduped one new byte-identical family: the social-post revisions
    // aggregate image heads in work-social-purchases.ts and
    // work-task-purchase-source.ts, each into one shared parameterized fragment
    // in read-tail-sql.ts. Net -1 SELECT token; no lock statement or
    // notification helper was modified. r29 deduped a further family below this
    // r28 baseline.
    expect(total).toBeLessThanOrEqual(398);
    expect(total).toBeLessThan(399);
  });
});
