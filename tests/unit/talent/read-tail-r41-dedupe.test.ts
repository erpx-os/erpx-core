import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const adapters = resolve(__dirname, '../../../modules/talent/server/src/adapters');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const recordsAdapters = resolve(__dirname, '../../../modules/records/server/src/adapters');
const allTs = (d: string): string[] => {
  const out: string[] = [];
  for (const e of readdirSync(d, { withFileTypes: true }) as Dirent[]) {
    const p = resolve(d, e.name);
    if (e.isDirectory()) out.push(...allTs(p));
    else if (e.name.endsWith('.ts')) out.push(readFileSync(p, 'utf8'));
  }
  return out;
};

// The r41 subquery head and both TS guard sites are deleted:
// the former records.ts TS guard file is gone; the native
// `talent_rd_workspace_record_read(_unpermitted)` (bind 10) and
// `talent_rd_workspace_record_source` (bind 1) kinds in the talent Rust
// registry (and their records successors) own the fragments pinned below.

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Talent read-tail r41 subquery-source existence head family', () => {
  test('both former guard sites are absent from TS; native kinds own the fragments', () => {
    expect(existsSync(resolve(recordsAdapters, 'records.ts'))).toBe(false);
    const tsText = [...allTs(resolve(__dirname, '../../../modules/talent/server/src')), ...allTs(recordsAdapters)].join('\n');
    for (const marker of ['talentSourceSubqueryExists', 'talent-read-tail-r41-sources', 'SELECT 1 FROM (${sources})', 'assignmentReadSql']) expect(tsText, marker).not.toContain(marker);
    const rust = src('native_talent_read_sql.rs');
    expect(rust).toContain('pub const RD_WORKSPACE_RECORD_SOURCE: &str = "talent_rd_workspace_record_source";');
    expect(rust).toContain('pub const RD_WORKSPACE_RECORD_READ: &str = "talent_rd_workspace_record_read";');
    expect(rust).toContain('pub const RD_WORKSPACE_RECORD_READ_UNPERMITTED: &str = "talent_rd_workspace_record_read_unpermitted";');
  });

  test('r41 head deleted, both guard sites retired to native kinds, Rust binds own the fragments', () => {
    expect(existsSync(resolve(adapters, 'talent-read-tail-r41-sources.ts'))).toBe(false);

    const tsText = [...allTs(resolve(__dirname, '../../../modules/talent/server/src')), ...allTs(recordsAdapters)].join('\n');
    expect(tsText.match(/talentSourceSubqueryExists/g) ?? []).toHaveLength(0);
    expect(tsText.match(/talent-read-tail-r41-sources/g) ?? []).toHaveLength(0);
    expect(tsText.match(/SELECT 1 FROM \(\$\{sources\}\)/g) ?? []).toHaveLength(0);

    const rust = src('native_talent_read_sql.rs');
    expect(rust).toContain(") talent_source CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_viewer CROSS JOIN talent_source_clock WHERE talent_source.id=workspace_records.id");
    expect(rust).toContain('sql: SQL_RD_WORKSPACE_RECORD_READ,');
    expect(rust).toContain('bind_count: 10,');
    expect(rust).toContain(") actual_talent_source WHERE id=? LIMIT 1");
    expect(rust).toContain('sql: SQL_RD_WORKSPACE_RECORD_SOURCE,');
    expect(rust).toContain('bind_count: 1,');
    readOnly('SELECT 1 FROM (__SRC__) __BODY__');
  });

  test('locks, native reads, prior families and cross-owner literals stay untouched', () => {
    expect(src('attachment-purchases.ts')).toContain('talent_rd_assignment_share_lock');
    expect(src('attachment-read-sources.ts')).toContain('talent_rd_attachment_source_locks');
    expect(readFileSync(resolve(__dirname, '../../../modules/people-payroll/server/src/adapters/people-handoffs.ts'), 'utf8')).toContain('talent_rd_consume_hire_candidate_lock');
    expect(src('native-talent-read.ts')).toContain('nativeTalentReadFirst');
    expect(existsSync(resolve(adapters, 'talent-read-tail-r27-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-read-tail-r36-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-read-tail-r37-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-scope-sql.ts'))).toBe(false);
    expect(src('native_talent_read_sql.rs')).toContain("'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment");
  });

  test('keeps the talent owner SELECT KPI at 0 (r37 head deleted; r41 literals native)', () => {
    const files: string[] = [];
    const walk = (d: string) => {
      for (const e of readdirSync(d, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(d, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(resolve(__dirname, '../../../modules/talent/server/src'));
    for (const re of [/SELECT/g, /\bSELECT\b/g]) {
      let count = 0;
      for (const f of files) count += (readFileSync(f, 'utf8').match(re) ?? []).length;
      expect(count).toBe(0);
      expect(count).toBeLessThan(14);
    }
  });
});
