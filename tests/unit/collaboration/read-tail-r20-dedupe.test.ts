import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const purchases = readFileSync(resolve(adapters, 'work-social-purchases.ts'), 'utf8');
// Byte-identical identity prefix that appeared in both social_agent_replies
// lease guards in work-social-purchases.ts. Only the trailing state predicate
// differs, so the prefix is parameterized and the binds stay in the same order.
const PREFIX = 'SELECT 1 FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=? AND post_id=? AND lease_token=? AND actor_json=? AND owner_type=? AND owner_id=?';
const FAILURE_TAIL = " AND state IN ('running','failed')";
const COMPLETE_TAIL = " AND state=? AND (? IN ('reserve','images') OR lease_until=0) AND (?='failure' OR state='completed' OR lease_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";

// socialAgentReplyLeaseIdentity retired (lane 149): both lease guards are
// planned by the native work_social_agent_reply_lease_* kinds; the literals
// above pin the pre-dedupe bytes against the Rust plan.
describe('Collaboration read-tail r20 parameterized lease-identity family', () => {
  test('the native plans stay byte-identical to both pre-dedupe literals', () => {
    expect(planSql('work_social_agent_reply_lease_identity')).toBe(PREFIX + FAILURE_TAIL);
    expect(planSql('work_social_agent_reply_lease_state_guard')).toBe(PREFIX + COMPLETE_TAIL);
    expect(PREFIX.split('SELECT ').length - 1).toBe(1);
  });

  test('the TS fragment is absent and the purchase sites use owner kinds', () => {
    expect(shared.match(/socialAgentReplyLeaseIdentity/g) ?? []).toHaveLength(0);
    expect(purchases.match(/socialAgentReplyLeaseIdentity/g) ?? []).toHaveLength(0);
    expect(purchases).toContain("'work_social_agent_reply_lease_identity'");
    expect(purchases).toContain("'work_social_agent_reply_lease_state_guard'");
    expect(purchases).not.toContain(PREFIX);
  });

  test('keeps the fragment read-only and leaves FOR UPDATE / lock semantics untouched', () => {
    const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
    expect(PREFIX).not.toMatch(lockRe);
    expect(planSql('work_social_agent_reply_lease_identity')).not.toMatch(lockRe);
    expect(planSql('work_social_agent_reply_lease_state_guard')).not.toMatch(lockRe);
    // The two owner kinds only select a state predicate; no lock token is added.
    for (const line of purchases.split('\n').filter(l => l.includes("'work_social_agent_reply_lease_"))) {
      expect(line).not.toMatch(lockRe);
    }
    // Existing lock statements in the caller are preserved verbatim.
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
  });
});

describe('Collaboration read-tail r20 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r20 BEFORE=412 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r20 deduped the 2x byte-identical social_agent_replies lease-identity
    // prefix in work-social-purchases.ts into one shared parameterized fragment.
    // r21 lowers the exact count further, so assert the r20 ceiling (as r17/r18/r19
    // do) instead of freezing a total that the next retirement slice must reduce.
    expect(total).toBeLessThan(412);
  });
});
