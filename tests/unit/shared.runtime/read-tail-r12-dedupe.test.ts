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

// Pre-dedupe literal copied from HEAD, used only as a byte-identity oracle.
// It is a multiline executive_reports read whose nested share EXISTS predicate
// carries the r9 share-literal shape and alias; r12 rebuilt the whole read from
// the canonical executive_reports builder and r15 composes the nested share
// from the executive_report_shares builder. The literal below is the oracle.
const pre = [
  'SELECT r.id FROM executive_reports r WHERE r.company_id=? AND r.id>?\n      AND (r.owner_id=? OR EXISTS(SELECT 1 FROM executive_report_shares s WHERE s.report_id=r.id AND s.company_id=r.company_id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?)))\n      ORDER BY r.id LIMIT ?',
];
const suffix = ' r WHERE r.company_id=? AND r.id>?\n      AND (r.owner_id=? OR EXISTS(SELECT 1 FROM executive_report_shares s WHERE s.report_id=r.id AND s.company_id=r.company_id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?)))\n      ORDER BY r.id LIMIT ?';
const nestedShare = 'EXISTS(SELECT 1 FROM executive_report_shares s WHERE s.report_id=r.id AND s.company_id=r.company_id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?))';

const callers = [
  ['executive/mcp.ts', 1],
] as const;

describe('Runtime read-tail r12 executive_reports mcp dashboards read', () => {
  test('canonical helper renders byte-identical SQL and stays read-only', () => {
    expect(executiveReportsSql('r.id', suffix)).toBe(pre[0]);
    for (const sql of pre) readOnly(sql);
    expect(pre[0]).toContain(nestedShare);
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
      expect(text, `${name} :: pre literal`).not.toContain(pre[0]);
      expect(text).not.toContain(nestedShare);
      expect(text.match(/executiveReportsSql\(/g) ?? []).toHaveLength(count);
      expect(text.match(/executiveReportSharesSql\(/g) ?? []).toHaveLength(1);
      uses += count;
    }
    expect(uses).toBe(1);
  });

  test('control-plane lock and migration SQL is untouched', () => {
    const reports = src('executive/reports.ts');
    const migrations = src('runtime/migrations.ts');
    const controlPlane = src('postgres/control_plane.rs');
    const postgres = src('runtime/postgres.ts');
    const contract = JSON.parse(src('read-tail-sources.json')) as Record<string, string>;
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
    expect(postgres).not.toContain('executiveReportsSql');
  });

  test('r5-r11 families are not re-deduped', () => {
    const shared = src('read-tail-sql.ts');
    const contract = JSON.parse(src('read-tail-sources.json')) as Record<string, string>;
    for (const [key, shape] of [
      ['holdingBindings', 'SELECT {columns} FROM holding_bindings{suffix}'],
      ['executiveGenerationJobs', 'SELECT {columns} FROM executive_generation_jobs{suffix}'],
      ['runtimeHealth', 'SELECT {columns} FROM runtime_health{suffix}'],
      ['executiveExternalTokens', 'SELECT {columns} FROM executive_external_tokens{suffix}'],
      ['executiveReportShares', 'SELECT {columns} FROM executive_report_shares{suffix}'],
      ['executiveReportRevisions', 'SELECT {columns} FROM executive_report_revisions WHERE report_id=?{suffix}'],
      ['executiveReports', 'SELECT {columns} FROM executive_reports{suffix}'],
    ]) {
      expect(contract[key]).toBe(shape);
      expect(Object.values(contract).filter(value => value === shape)).toHaveLength(1);
    }
    expect(shared).not.toContain('SELECT {columns} FROM');
  });

  test('retirement:ts-statements stays strictly below the r12 BEFORE=42 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(42);
  });
});
