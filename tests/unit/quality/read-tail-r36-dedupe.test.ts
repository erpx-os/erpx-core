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

// The retired helper rendered both attachment source SELECTs through
// evidenceHead. The native purchase-source successors carry the same
// projection, FROM relation and two-bind WHERE tail (the hold statement
// inlines the purchase rows); SQL and bind order must not change. Digests
// are the registry pins for the two native kinds.
const renderings = [
  {
    name: 'hold',
    rust: 'SQL_ATTACHMENT_PURCHASE_HOLD_SOURCE',
    head: 'SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (',
    tail: 'actual_quality_source WHERE id=? AND company_id=?',
    digest: 'f43a021c4b9060f771b29a1cadb1bbad90af03415271922c094f1d32a372937e',
  },
  {
    name: 'spec',
    rust: 'SQL_ATTACHMENT_PURCHASE_SPEC_SOURCE',
    head: "SELECT id,company_id,NULL::text branch_id,NULL::text department_id,'advanced' kind,(to_jsonb(s)-'version'-'updated_at')::text image FROM inventory_quality_specs s WHERE id=? AND company_id=?",
    tail: "SELECT id,company_id,NULL::text branch_id,NULL::text department_id,'advanced' kind,(to_jsonb(s)-'version'-'updated_at')::text image FROM inventory_quality_specs s WHERE id=? AND company_id=?",
    digest: 'accb851cd449aaa9bfef339b2a1e8961473f1d46a849fa5f2e6818dc2f72b4e5',
  },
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

describe('quality read-tail r36 attachment source head dedupe', () => {
  test.each(renderings)('source $name is byte-identical in the native successor', (r) => {
    const sql = rustSql(r.rust);
    expect(sha(sql)).toBe(r.digest);
    expect(sql.startsWith('SELECT id,company_id,')).toBe(true);
    expect(sql.startsWith(r.head)).toBe(true);
    expect(sql).toContain(r.tail);
    expect(sql.endsWith('WHERE id=? AND company_id=?')).toBe(true);
    expect(sql.match(/\?/g)).toHaveLength(2);
    expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the retired helper owns no inline SELECT and the native kinds are registered', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-attachment-source-select-sql.ts'))).toBe(false);
    expect(read('adapters/native_quality_read_sql.rs')).toContain('pub const RD_ATTACHMENT_PURCHASE_HOLD_SOURCE');
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
  });

  test('the source read moves to the native plan and keeps the [targetId, companyId] bind order', () => {
    const callers = read('adapters/attachment-purchases.ts');
    expect(callers).toContain('nativeQualityPlanFirst<{image:string;kind:string}>');
    expect(callers).toContain('target==="hold"?"quality_rd_attachment_purchase_hold_source":"quality_rd_attachment_purchase_spec_source",[targetId,actor.companyId]');
    expect(callers.match(/qualityAttachmentSourceSelect\(/g)).toBeNull();
    expect(callers).toContain('nativeQualityGuardAssertion(database,key,"quality-file-source",scope.kind==="spec"?"quality_rd_attachment_purchase_guard_spec_release":scope.permission==="quality.inspect"?"quality_rd_attachment_purchase_guard_hold_inspect":scope.permission==="quality.release"?"quality_rd_attachment_purchase_guard_hold_release":"quality_rd_attachment_purchase_guard_hold_hold",[scope.targetId,scope.companyId,scope.witness,actor.branchId,actor.branchId,actor.departmentId,actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role])');
    expect(callers).not.toContain('assertion(database,key,"quality-file-source",');
    expect(callers).not.toContain('.bind(targetId,actor.companyId).first');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('pub const RD_ATTACHMENT_PURCHASE_HOLD_SOURCE');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('pub const RD_ATTACHMENT_PURCHASE_SPEC_SOURCE');
  });

  test('protected locks and native registry are untouched', () => {
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/purchase-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_PURCHASE_SOURCES');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
  });

  test('retirement:ts-statements is strictly lower than the BEFORE=26 baseline', () => {
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBeLessThan(26);
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBe(0);
    expect(kpi(/SELECT /g)).toBe(0);
  });
});
