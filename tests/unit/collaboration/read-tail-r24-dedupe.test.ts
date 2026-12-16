import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const purchases = readFileSync(resolve(adapters, 'work-social-purchases.ts'), 'utf8');
const draftPolicy = readFileSync(resolve(adapters, 'work-social-draft-policy.ts'), 'utf8');
// Byte-identical owner-scoped post existence guards that appeared at two read
// sites: the retained handover-publish source witness and the system-post
// capability check. Only the trailing predicate varies, so it is parameterized;
// the fixed prefix, bind order and lock semantics stay in place.
const AUTHOR = 'SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND author_id=?';
const SYSTEM = "SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND kind='system'";
const INLINE = 'SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND ';

// socialPostByIdGuard and its socialPostScopedRead head retired (lane 149):
// both guards are planned by the native work_social_handover_author_guard
// and work_social_system_post kinds; literals above pin the Rust plan bytes.
describe('Collaboration read-tail r24 parameterized post-by-id guard family', () => {
  test('the native plans stay byte-identical to both pre-dedupe literals', () => {
    expect(planSql('work_social_handover_author_guard')).toBe(AUTHOR);
    expect(planSql('work_social_system_post')).toBe(SYSTEM);
    // Each guard contributes exactly one SELECT; the varying tail adds none.
    expect(AUTHOR.split('SELECT ').length - 1).toBe(1);
    expect(SYSTEM.split('SELECT ').length - 1).toBe(1);
  });

  test('the TS fragments are absent and both purchase sites use owner kinds', () => {
    expect(shared.match(/socialPostByIdGuard/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialPostScopedRead/g) ?? []).toHaveLength(0);
    expect(purchases.match(/socialPostByIdGuard/g) ?? []).toHaveLength(0);
    expect(draftPolicy.match(/socialPostByIdGuard/g) ?? []).toHaveLength(0);
    expect(purchases).toContain("'work_social_handover_author_guard'");
    expect(draftPolicy).toContain("'work_social_system_post'");
    expect(purchases).not.toContain(INLINE);
    expect(draftPolicy).not.toContain(INLINE);
  });

  test('keeps the emitted SQL read-only and leaves FOR UPDATE / lock semantics untouched', () => {
    const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
    for (const sql of [AUTHOR, SYSTEM]) expect(sql).not.toMatch(lockRe);
    for (const line of [...purchases.split('\n'), ...draftPolicy.split('\n')].filter(l => l.includes("'work_social_handover_author_guard'") || l.includes("'work_social_system_post'"))) {
      expect(line).not.toMatch(lockRe);
    }
  });

  test('bind order at the two former inline call sites is unchanged', () => {
    expect(purchases).toContain('[command.id,actor.companyId,actor.userId]');
    expect(draftPolicy).toContain('[command.id,actor.companyId]');
  });
});

describe('Collaboration read-tail r24 retirement check', () => {
  test('retirement:ts-statements stays strictly below the BEFORE=407 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r24 deduped the 2x byte-identical post-by-id guard prefix into one shared
    // parameterized fragment in read-tail-sql.ts.
    expect(total).toBeLessThanOrEqual(403);
    expect(total).toBeLessThan(407);
  });
});
