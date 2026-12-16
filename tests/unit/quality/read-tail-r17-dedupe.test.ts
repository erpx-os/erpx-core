import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const rustSql = (name: string) => {
  const sql = read('adapters/native_quality_read_sql.rs').match(new RegExp('const ' + name + ': &str = r#"([\\s\\S]*?)"#;'))?.[1];
  if (sql === undefined) throw new Error(`missing ${name}`);
  return sql;
};
const assignments = '(SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) m';

// Pre-dedupe assignment-recipient predicate copied byte-for-byte from HEAD.
const recipient = `m.company_id=h.company_id
 AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND iam_role_allows(m.role,m.company_id,CASE WHEN h.status IN ('awaiting_release','cancel_pending') THEN 'quality.release' ELSE 'quality.inspect' END)
 AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=h.branch_id))
 AND NOT iam_same_person(m.user_id,h.created_by,h.company_id)
 AND (h.status<>'cancel_pending' OR NOT iam_same_person(m.user_id,h.cancel_requested_by,h.company_id))
 AND (h.status<>'awaiting_release' OR NOT iam_same_person(m.user_id,h.last_inspector,h.company_id))`;

describe('quality alert recipient family dedupe (r17)', () => {
  test('the native quality_rd_alerts successor inlines both recipient SELECTs byte-for-byte', () => {
    const sql = rustSql('SQL_ALERTS');
    expect(sql).toContain(`SELECT 1 FROM ${assignments} WHERE ${recipient}\n             AND m.user_id=?`);
    expect(sql).toContain(`SELECT COUNT(DISTINCT m.user_id) FROM ${assignments} WHERE ${recipient}`);
    expect(sql.split(recipient)).toHaveLength(3);
  });
  test('the alert reader routes through the native plan with no inline recipient SELECTs', () => {
    const text = read('adapters/alerts.ts');
    expect(text.match(/qualityAlertRecipientSql\(/g)).toBeNull();
    expect(text).toContain('nativeQualityPlanAll<Alert>("quality_rd_alerts"');
    expect(text).not.toContain('SELECT 1 FROM (');
    expect(text).not.toContain('SELECT COUNT(DISTINCT m.user_id)');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-alert-recipient-sql.ts'))).toBe(false);
    expect(read('adapters/native_quality_read_sql.rs')).toContain('SELECT COUNT(DISTINCT m.user_id)');
  });
  test('the retired helper is read-only; descriptor cutover, locks and r1-r16 helpers stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-alert-recipient-sql.ts'))).toBe(false);
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-lineage-recursion-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-work-scope-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/native-source-wrapper-sql.ts'))).toBe(false);
  });
});

describe('quality read-tail r17 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=75 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(75);
    expect(total).toBe(0);
  });
});
