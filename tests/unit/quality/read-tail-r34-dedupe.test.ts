import { describe, expect, test, vi } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));
const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const rustSql = (name: string) => {
  const sql = read('adapters/native_quality_read_sql.rs').match(new RegExp('const ' + name + ': &str = r#"([\\s\\S]*?)"#;'))?.[1];
  if (sql === undefined) throw new Error(`missing ${name}`);
  return sql;
};

// Pre-dedupe assignment-recipient predicate copied byte-for-byte from HEAD.
const recipient = `m.company_id=h.company_id
 AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND iam_role_allows(m.role,m.company_id,CASE WHEN h.status IN ('awaiting_release','cancel_pending') THEN 'quality.release' ELSE 'quality.inspect' END)
 AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=h.branch_id))
 AND NOT iam_same_person(m.user_id,h.created_by,h.company_id)
 AND (h.status<>'cancel_pending' OR NOT iam_same_person(m.user_id,h.cancel_requested_by,h.company_id))
 AND (h.status<>'awaiting_release' OR NOT iam_same_person(m.user_id,h.last_inspector,h.company_id))`;

const assignments = '(SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) m';

// The retired helper rendered both recipient SELECTs through evidenceHead.
// The native quality_rd_alerts successor inlines the identical FROM/WHERE and tail,
// so both fragments stay byte-identical and keep their binds.
const renderings = [
  ['1', '\n             AND m.user_id=?',
    `SELECT 1 FROM ${assignments} WHERE ${recipient}\n             AND m.user_id=?`],
  ['COUNT(DISTINCT m.user_id)', '',
    `SELECT COUNT(DISTINCT m.user_id) FROM ${assignments} WHERE ${recipient}`],
] as const;

const kpi = (pattern: RegExp) => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) {
        total += (readFileSync(path, 'utf8').match(pattern) ?? []).length;
      }
    }
  };
  walk(srcRoot);
  return total;
};

describe('quality read-tail r34 alert recipient head dedupe', () => {
  test.each(renderings)('projection %s is byte-identical in the native quality_rd_alerts successor', (projection, extra, before) => {
    const sql = rustSql('SQL_ALERTS');
    expect(sql).toContain(before);
    expect(sha(sql)).toBe('a4a995ef8f76d4d41ed4f43d47c1eb1bae7b62499d0d8a66b306e0ecd4b26303');
    expect(sql.match(/\?/g)).toHaveLength(4);
    expect(before).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the retired helper owns no inline SELECT and the native kind is registered', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-alert-recipient-sql.ts'))).toBe(false);
    expect(read('adapters/native_quality_read_sql.rs')).toContain('pub const RD_ALERTS: &str = "quality_rd_alerts";');
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
  });

  test('alerts.ts routes through the native plan and keeps the [userId, companyId, branchId, branchId] bind order', () => {
    const alerts = read('adapters/alerts.ts');
    expect(alerts).not.toContain('qualityAlertRecipientSql');
    expect(alerts).toContain('nativeQualityPlanAll<Alert>("quality_rd_alerts"');
    expect(alerts).toContain('[actor.userId,actor.companyId,actor.branchId,actor.branchId]');
    expect(read('adapters/native-quality-read.ts')).not.toContain('export const RD_ALERTS'); // retired export; Rust owns the kind
  });

  test('retirement:ts-statements is strictly lower than the BEFORE=28 baseline', () => {
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBe(0);
    expect(kpi(/SELECT /g)).toBe(0);
  });
});
