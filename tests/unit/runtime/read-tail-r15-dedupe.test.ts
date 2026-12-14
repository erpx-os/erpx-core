import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { executiveReportSharesSql, executiveReportsSql, holdingBindingsSql } from '../../../platform/runtime/server/src/adapters/read-tail-sql';

const srcRoot = resolve(__dirname, '../../../platform/runtime/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const tails = () =>
  JSON.parse(readFileSync(resolve(adapterDir, 'read-tail-sources.json'), 'utf8')) as Record<string, string>;
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-dedupe literals copied from HEAD at BEFORE=36, used only as byte-identity
// oracles. All five compose the existing executiveReportsSql /
// executiveReportSharesSql / holdingBindingsSql builders. The jobs literal had a
// newline + indentation before FROM; its oracle is the whitespace-normalized SQL
// the builder renders (the predicate and projection are unchanged).
const pre = [
  'EXISTS(SELECT 1 FROM executive_reports WHERE id=? AND version=?)',
  'EXISTS(SELECT 1 FROM executive_report_shares WHERE id=? AND version=? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>?))',
  "COALESCE((SELECT jsonb_agg(jsonb_build_object('id',id,'version',version) ORDER BY id) FROM executive_report_shares WHERE report_id=? AND revoked_at IS NULL),'[]'::jsonb)=?::jsonb",
];
const rendered = [
  `EXISTS(${executiveReportsSql('1', ' WHERE id=? AND version=?')})`,
  `EXISTS(${executiveReportSharesSql('1', ' WHERE id=? AND version=? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>?)')})`,
  `COALESCE((${executiveReportSharesSql("jsonb_agg(jsonb_build_object('id',id,'version',version) ORDER BY id)", ' WHERE report_id=? AND revoked_at IS NULL')}),'[]'::jsonb)=?::jsonb`,
];
const jobsPre = 'SELECT holding_id id,slug,display_name "displayName" FROM holding_bindings WHERE status=\'active\' ORDER BY holding_id';
const jobsRendered = holdingBindingsSql('holding_id id,slug,display_name "displayName"', " WHERE status='active' ORDER BY holding_id");
const jobsByIdRendered = holdingBindingsSql('holding_id, slug, display_name', " WHERE holding_id=? AND status='active'");
const billingCols = 'h.holding_id,h.slug,h.display_name,a.version,a.payment_mode';
const billingProjection = 'PROJECTION';
const billingSuffix = ` h LEFT JOIN (${billingProjection}) a ON a.holding_id=h.holding_id WHERE h.holding_id <> 'h003' ORDER BY h.display_name`;
const billingPre = `SELECT ${billingCols} FROM holding_bindings${billingSuffix}`;
const billingRendered = holdingBindingsSql(billingCols, billingSuffix);

const nestedShare = 'EXISTS(SELECT 1 FROM executive_report_shares s WHERE s.report_id=r.id AND s.company_id=r.company_id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?))';
const nestedShareRendered = `EXISTS(${executiveReportSharesSql('1', ' s WHERE s.report_id=r.id AND s.company_id=r.company_id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?)')})`;

describe('Runtime read-tail r15 report guards/share jsonb and holding bindings reads', () => {
  test('canonical helpers render byte-identical SQL for every family member and stay read-only', () => {
    for (let i = 0; i < pre.length; i++) expect(rendered[i]).toBe(pre[i]);
    for (const sql of rendered) readOnly(sql);
    expect(jobsRendered).toBe(jobsPre);
    expect(jobsByIdRendered).toBe("SELECT holding_id, slug, display_name FROM holding_bindings WHERE holding_id=? AND status='active'");
    expect(billingRendered).toBe(billingPre);
    expect(nestedShareRendered).toBe(nestedShare);
    for (const sql of [jobsRendered, jobsByIdRendered, billingRendered, nestedShareRendered]) readOnly(sql);
  });

  test('report guards are composed by reports.ts, never inlined', () => {
    const reports = src('executive/reports.ts');
    for (const literal of pre) expect(reports, `${literal}`).not.toContain(literal);
    expect(reports.match(/executiveReportsSql\(/g) ?? []).toHaveLength(3);
    expect(reports.match(/executiveReportSharesSql\(/g) ?? []).toHaveLength(5);
  });

  test('the r12 nested share is composed by mcp.ts, never inlined', () => {
    const mcp = src('executive/mcp.ts');
    expect(mcp).not.toContain(nestedShare);
    expect(mcp.match(/executiveReportSharesSql\(/g) ?? []).toHaveLength(1);
    expect(mcp.match(/executiveReportsSql\(/g) ?? []).toHaveLength(1);
  });

  test('holding bindings reads are composed by the named adapters, never inlined', () => {
    const jobs = src('runtime/jobs.ts');
    expect(jobs).not.toContain('SELECT holding_id id,slug,display_name "displayName"');
    expect(jobs).not.toContain('SELECT holding_id, slug, display_name FROM holding_bindings');
    // next-read-family-2: the three jobs reads are frozen constants now.
    expect(jobs.match(/holdingBindingsSql\(/g) ?? []).toHaveLength(0);
    expect(jobs).toContain('prepare(jobsActiveHoldingBindingsSql)');
    expect(jobs).toContain('prepare(jobsUsageHoldingBindingsSql)');
    expect(jobs).toContain('jobsHoldingBindingByIdSql,');
    const billing = src('billing-holding-facts.ts');
    expect(billing).not.toContain('FROM holding_bindings h LEFT JOIN');
    // Cut over after the r15 pin: billing reads now plan native kinds and
    // compose no holding_bindings builder at all.
    expect(billing.match(/holdingBindingsSql\(/g) ?? []).toHaveLength(0);
    expect(billing).toContain("planRuntimeControlPlane('runtime_rd_holding_exists',[id])");
    expect(billing).toContain("planRuntimeControlPlane('runtime_rd_holding_slug_by_id',[id])");
  });

  test('control-plane lock / guard and migration SQL is untouched', () => {
    const reports = src('executive/reports.ts');
    expect(reports).not.toContain('SELECT id FROM executive_reports WHERE id=? FOR UPDATE');
    expect(reports).not.toContain('EXISTS(SELECT 1 FROM executive_reports WHERE id=? AND owner_id=? AND version=?)');
    expect(reports).toContain('reportLockSql');
    expect(reports).toContain('reportVersionGuardSql');
    expect(tails().reportLock).toBe('SELECT id FROM executive_reports WHERE id=? FOR UPDATE');
    expect(tails().reportVersionGuard).toBe('EXISTS(SELECT 1 FROM executive_reports WHERE id=? AND owner_id=? AND version=?)');
    const migrations = src('runtime/migrations.ts');
    const postgres = src('runtime/postgres.ts');
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_migration_lock')");
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_migration_unlock')");
    expect(migrations).not.toContain('executiveReportsSql');
    expect(migrations).not.toContain('holdingBindingsSql');
    expect(postgres).not.toContain('executiveReportsSql');
    expect(postgres).not.toContain('holdingBindingsSql');
  });

  test('r1-r14 helpers are not re-deduped', () => {
    expect(Object.keys(tails()).sort()).toEqual([
      'executiveConnectionHoldingBinding',
      'executiveGenerationJobs',
      'executiveReportRevisions',
      'executiveReportShares',
      'executiveReports',
      'executiveTokenActive',
      'executiveTokenByHash',
      'holdingBindings',
      'jobsActiveHoldingBindings',
      'jobsHoldingBindingById',
      'jobsUsageHoldingBindings',
      'mcpDashboardHead',
      'mcpDashboardTail',
      'projectDependencyRowsHead',
      'projectOwnerOrMember',
      'projectOwnerOrMemberColumn',
      'reportByIdCompany',
      'reportByIdVersion',
      'reportLibraryJoin',
      'reportLock',
      'reportRevisionByVersion',
      'reportRevisionsRecent',
      'reportShareByIdVersion',
      'reportShareByRecipient',
      'reportShareForReportAlias',
      'reportShareForUser',
      'reportSharesById',
      'reportSharesByReport',
      'reportSharesSet',
      'reportVersionGuard',
      'runtimeHealth',
    ]);
    expect(tails()).not.toHaveProperty('executiveExternalTokens');
  });

  test('retirement:ts-statements records BEFORE=36 strictly lower to 0', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(36);
  });
});
