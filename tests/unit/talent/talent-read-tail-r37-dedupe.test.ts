import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/talent/server/src/adapters');
const src = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const recordsAdapters = resolve(__dirname, '../../../modules/records/server/src/adapters');
const srcRecords = (name: string) => readFileSync(resolve(recordsAdapters, name), 'utf8');
const platformComposition = resolve(__dirname, '../../../platform/composition/src');

describe('Talent read-tail r37 universal projection head family', () => {
  test('r37 head and scope-sql deleted; domain schema symbols deleted', () => {
    expect(existsSync(resolve(srcRoot, 'talent-read-tail-r37-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'talent-scope-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, '../domain/talent.ts'))).toBe(false);
    const rustWork = readFileSync(resolve(srcRoot, '../domain/talent_work.rs'), 'utf8');
    expect(rustWork).toContain('pub fn talent_work_items(');
  });

  test('no universal head remains and no delegating named helper (r32/r37 retired)', () => {
    expect(existsSync(resolve(srcRoot, 'talent-read-tail-r37-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'talent-scope-sql.ts'))).toBe(false);

    // Former r32 delegating helper deleted; both former callers retired
    // their TS head, and the native registry owns the rendered rows.
    expect(existsSync(resolve(srcRoot, 'talent-read-tail-r32-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'metric-purchases.ts'))).toBe(false);
    const metric = src('native-metric-gate.ts');
    expect(metric).not.toContain('talentSourceRows');
    // talentMetricSource SQL retired: its sql had no consumer (both exec
    // callers execute native RD_EXEC_* kinds, reading only source.args).
    expect(metric.split('${selectProjection(').length - 1).toBe(0);
    expect(metric).not.toContain('FROM talent_requisitions');
    expect(existsSync(resolve(srcRoot, 'record-purchases.ts'))).toBe(false);
    // Shim deletion (W331 section 1, W534/r22/r31/r41 precedent):
    // adapters/records.ts is gone (talentSourceRows / selectProjection
    // head deleted with it); the talent source point read is Rust-owned
    // by records_rd_talent_workspace_record_source in
    // talent_record_scope.rs, consumed by the composition gate.
    expect(existsSync(resolve(recordsAdapters, 'records.ts'))).toBe(false);
    const record = srcRecords('talent_record_scope.rs');
    expect(record).toContain('RD_TALENT_WORKSPACE_RECORD_SOURCE');
    expect(record).toContain('"records_rd_talent_workspace_record_source"');
    expect(record).toContain('pub fn talent_workspace_record_source_sql()');
    expect(record).toContain('TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT: usize = 1');
    expect(record).not.toContain('talentSourceRows');
    expect(record.split('${selectProjection(').length - 1).toBe(0);
    const composition = readFileSync(resolve(platformComposition, 'records.rs'), 'utf8');
    expect(composition).toContain('let probe_sql = renumber(&talent_workspace_record_source_sql());');
    const rust = src('native_talent_read_sql.rs');
    expect(rust).toContain('SELECT * FROM talent_requisitions');
    expect(rust).toContain('SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id');
    expect(rust).toContain("SELECT r.id,r.company_id,r.branch_id,r.department_id,'requisition' kind,'recruit.positions' capability FROM talent_requisitions r");
  });

  test('locks, owner boundary and native read ports stay untouched', () => {
    expect(src('attachment-read-sources.ts')).toContain('talent_rd_attachment_source_locks');
    expect(src('attachment-purchases.ts')).toContain('talent_rd_assignment_share_lock');
    expect(readFileSync(resolve(__dirname, '../../../modules/people-payroll/server/src/adapters/people-handoffs.ts'), 'utf8')).toContain('talent_rd_consume_hire_candidate_lock');
    expect(src('native-talent-read.ts')).toContain('nativeTalentReadFirst');
    // talentActorScopeSelect retired: the native RD_SCOPE_* statements own the
    // `... allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope` head.
    expect(existsSync(resolve(srcRoot, 'talent-scope-sql.ts'))).toBe(false);
    expect(src('native_talent_read_sql.rs')).toContain('allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope');
    // talentCompanyScopeCte retired: the native RD_CANDIDATE_PRIVACY_WORKSPACE /
    // RD_PRODUCT_* statements own the same Company-only scope head.
    expect(existsSync(resolve(srcRoot, 'talent-read-tail-r37-sources.ts'))).toBe(false);
    expect(src('product-entry.ts')).not.toContain('talentCompanyScopeCte');
    expect(src('native_talent_read_sql.rs')).toContain('(SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id)');
    expect(existsSync(resolve(srcRoot, 'talent-read-tail-r36-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'talent-read-tail-r32-sources.ts'))).toBe(false);
  });

  test('lowers the talent owner SELECT KPI strictly below BEFORE=44 to 0', () => {
    const files: string[] = [];
    const walk = (d: string) => {
      for (const e of readdirSync(d, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(d, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(resolve(__dirname, '../../../modules/talent/server/src'));
    let count = 0;
    for (const f of files) count += (readFileSync(f, 'utf8').match(/SELECT/g) ?? []).length;
    expect(count).toBe(0);
    expect(count).toBeLessThan(44);
  });
});
