import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { executiveReportsSql } from '../../../platform/runtime/server/src/adapters/read-tail-sql';

const srcRoot = resolve(__dirname, '../../../platform/runtime/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-dedupe literals copied from HEAD, used only as byte-identity oracles.
const pre = [
  'SELECT * FROM executive_reports WHERE id=? AND company_id=?',
  'SELECT r.*,s.definition_json shared_definition FROM executive_reports r LEFT JOIN executive_report_shares s ON s.report_id=r.id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?) WHERE r.company_id=? AND ((r.owner_id=? AND ?=1) OR s.id IS NOT NULL) ORDER BY r.updated_at DESC LIMIT 200',
];

const callers = [
  ['executive/reports.ts', 3],
] as const;

describe('Runtime read-tail r11 executive_reports parameterized family', () => {
  test('canonical helper renders byte-identical SQL for every family member and stays read-only', () => {
    expect(executiveReportsSql('*', ' WHERE id=? AND company_id=?')).toBe(pre[0]);
    expect(executiveReportsSql('r.*,s.definition_json shared_definition', ' r LEFT JOIN executive_report_shares s ON s.report_id=r.id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?) WHERE r.company_id=? AND ((r.owner_id=? AND ?=1) OR s.id IS NOT NULL) ORDER BY r.updated_at DESC LIMIT 200')).toBe(pre[1]);
    for (const sql of pre) readOnly(sql);
  });

  test('the family is one owner literal, composed by every named adapter, never inlined', () => {
    const shared = src('read-tail-sql.ts');
    const contract = JSON.parse(src('read-tail-sources.json')) as Record<string, string>;
    expect(contract.executiveReports).toBe('SELECT {columns} FROM executive_reports{suffix}');
    expect(Object.values(contract).filter(value => value.startsWith('SELECT {columns} FROM executive_reports'))).toHaveLength(1);
    expect(contract.executiveReports.match(/\{columns\}/g) ?? []).toHaveLength(1);
    expect(contract.executiveReports.match(/\{suffix\}/g) ?? []).toHaveLength(1);
    expect(shared).not.toContain('SELECT');
    expect(shared).toContain('sources.executiveReports');
    readOnly(contract.executiveReports);
    let uses = 0;
    for (const [name, count] of callers) {
      const text = src(name);
      for (const literal of pre) expect(text, `${name} :: ${literal}`).not.toContain(literal);
      expect(text.match(/executiveReportsSql\(/g) ?? []).toHaveLength(count);
      uses += count;
    }
    expect(uses).toBe(3);
  });

  test('control-plane lock and migration SQL is untouched', () => {
    const reports = src('executive/reports.ts');
    const migrations = src('runtime/migrations.ts');
    const controlPlane = src('postgres/control_plane.rs');
    const postgres = src('runtime/postgres.ts');
    const contract = JSON.parse(src('read-tail-sources.json')) as Record<string, string>;
    // Report lock / version guard stay in the closed contract, not family members.
    expect(reports.match(/reportLockSql/g) ?? []).toHaveLength(5);
    expect(reports.match(/reportVersionGuardSql/g) ?? []).toHaveLength(4);
    expect(reports).not.toContain('const REPORT_LOCK_SQL');
    expect(reports).not.toContain('const REPORT_VERSION_GUARD_SQL');
    expect(contract.reportLock).toBe('SELECT id FROM executive_reports WHERE id=? FOR UPDATE');
    expect(contract.reportVersionGuard).toBe('EXISTS(SELECT 1 FROM executive_reports WHERE id=? AND owner_id=? AND version=?)');
    expect(controlPlane).toContain('pub const MIGRATION_LOCK: &str = "SELECT pg_advisory_lock(714928001)"');
    expect(controlPlane).toContain('pub const MIGRATION_UNLOCK: &str = "SELECT pg_advisory_unlock(714928001)"');
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_migration_lock')");
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_migration_unlock')");
    expect(migrations).not.toContain('pg_advisory_lock(');
    expect(migrations).not.toContain('executiveReportsSql');
    expect(postgres).not.toContain('executiveReportsSql');
  });

  test('r5-r10 families are not re-deduped', () => {
    const shared = src('read-tail-sql.ts');
    const contract = JSON.parse(src('read-tail-sources.json')) as Record<string, string>;
    for (const [key, shape] of [
      ['holdingBindings', 'SELECT {columns} FROM holding_bindings{suffix}'],
      ['executiveGenerationJobs', 'SELECT {columns} FROM executive_generation_jobs{suffix}'],
      ['runtimeHealth', 'SELECT {columns} FROM runtime_health{suffix}'],
      ['executiveExternalTokens', 'SELECT {columns} FROM executive_external_tokens{suffix}'],
      ['executiveReportShares', 'SELECT {columns} FROM executive_report_shares{suffix}'],
      ['executiveReportRevisions', 'SELECT {columns} FROM executive_report_revisions WHERE report_id=?{suffix}'],
    ]) {
      expect(contract[key]).toBe(shape);
      expect(Object.values(contract).filter(value => value === shape)).toHaveLength(1);
    }
    expect(shared).not.toContain('SELECT {columns} FROM');
  });

  test('retirement:ts-statements stays strictly below the r11 BEFORE=43 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(43);
  });
});
