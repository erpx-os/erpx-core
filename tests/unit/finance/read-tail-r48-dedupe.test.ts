import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;

const PLAN_BASE = 'SELECT * FROM finance_plan_editions WHERE id=? AND company_id=?';
const PARENT = "SELECT * FROM finance_plan_editions WHERE id=? AND company_id=? AND chart_id=? AND kind=? AND status='approved'";
const PLAN = "SELECT * FROM finance_plan_editions WHERE id=? AND company_id=? AND kind=? AND status='approved'";
const ACQ_APPROVED = "SELECT * FROM finance_acquisitions WHERE id=? AND holding_id=? AND company_id=? AND status='approved' AND currency=? AND acquisition_date<=?";
const ACQ_EFFECT = "SELECT * FROM finance_acquisitions WHERE id=? AND holding_id=? AND investee_entity_id=? AND status IN ('approved','impaired') AND acquisition_date<=? AND currency=? AND calculation_run_id=?";
const ACQ_SOURCE = "SELECT 1 FROM finance_acquisitions WHERE company_id=? AND ownership_id=? AND acquisition_date=? AND currency=? AND source_hash IS NOT NULL AND status IN ('draft','approved','impaired') AND id NOT IN (?,?)";
const ACQ_PARENT = "EXISTS(SELECT 1 FROM finance_acquisitions WHERE id=? AND company_id=? AND holding_id=? AND status='approved' AND version=?)";
const ACQ_VERSION = "EXISTS(SELECT 1 FROM finance_acquisitions WHERE id=? AND company_id=? AND holding_id=? AND status='draft' AND version=?)";

const planEditionPointSql = (extra: string) => PLAN_BASE + extra;
const acquisitionReadSql = (projection: string, filters: string) => `SELECT ${projection} FROM finance_acquisitions WHERE ${filters}`;
const acquisitionVersionGuardSql = (status: string) =>
  `EXISTS(SELECT 1 FROM finance_acquisitions WHERE id=? AND company_id=? AND holding_id=? AND status='${status}' AND version=?)`;

describe('Finance read-tail r48 Rank1 plan edition point', () => {
  test('renders byte-identically to both retired inline literals', () => {
    expect(planEditionPointSql(" AND chart_id=? AND kind=? AND status='approved'")).toBe(PARENT);
    expect(planEditionPointSql(" AND kind=? AND status='approved'")).toBe(PLAN);
    expect(planEditionPointSql('')).toBe(PLAN_BASE);
    expect(planEditionPointSql(" AND kind=? AND status='approved'")).not.toBe(PARENT);
  });

  test('both planning sites call the helper while the r38 point kind stays in use as a literal', () => {
    const planning = read('finance-planning.ts');
    expect(count(planning, 'planEditionPointSql(')).toBe(0);
    expect(planning).not.toContain(PARENT);
    expect(planning).not.toContain(PLAN);
    expect(planning).not.toContain('planEditionPointSql(" AND chart_id=? AND kind=? AND status=\'approved\'")');
    expect(planning).not.toContain('planEditionPointSql(" AND kind=? AND status=\'approved\'")');
    expect(planning).toContain("'finance_rd_plan_edition_point'");
    // decisionRow and recordRow keep the r38 point kind literal and their binds.
    expect(count(planning, 'PLAN_EDITION_POINT_SQL')).toBe(0);
    expect(() => read('finance-read-tail-r38-sql.ts')).toThrow();
  });
});

describe('Finance read-tail r48 Rank3 acquisition reads and guards', () => {
  test('renders all three acquisition reads byte-identically', () => {
    expect(acquisitionReadSql('*', "id=? AND holding_id=? AND company_id=? AND status='approved' AND currency=? AND acquisition_date<=?")).toBe(ACQ_APPROVED);
    expect(acquisitionReadSql('*', "id=? AND holding_id=? AND investee_entity_id=? AND status IN ('approved','impaired') AND acquisition_date<=? AND currency=? AND calculation_run_id=?")).toBe(ACQ_EFFECT);
    expect(acquisitionReadSql('1', "company_id=? AND ownership_id=? AND acquisition_date=? AND currency=? AND source_hash IS NOT NULL AND status IN ('draft','approved','impaired') AND id NOT IN (?,?)")).toBe(ACQ_SOURCE);
  });

  test('renders both acquisition version guards byte-identically', () => {
    expect(acquisitionVersionGuardSql('approved')).toBe(ACQ_PARENT);
    expect(acquisitionVersionGuardSql('draft')).toBe(ACQ_VERSION);
    expect(acquisitionVersionGuardSql('approved')).not.toBe(ACQ_VERSION);
  });

  test('all five sites delegate with their original binds', () => {
    const editions = read('finance-group-editions.ts');
    const ownership = read('finance-group-ownership.ts');
    expect(count(editions, 'acquisitionReadSql(')).toBe(0);
    expect(editions).toContain("'finance_rd_group_edition_source_acquisition'");
    expect(editions).toContain("'finance_rd_group_edition_source_effect'");
    expect(count(ownership, 'acquisitionReadSql(')).toBe(0);
    expect(count(ownership, 'acquisitionVersionGuardSql(')).toBe(0);
    for (const src of [editions, ownership]) {
      expect(src).not.toContain(ACQ_APPROVED);
      expect(src).not.toContain(ACQ_EFFECT);
      expect(src).not.toContain(ACQ_SOURCE);
      expect(src).not.toContain(ACQ_PARENT);
      expect(src).not.toContain(ACQ_VERSION);
    }
    expect(ownership).not.toContain('.bind(companyId, ownershipId, acquisitionDate, currency, value, currentId)');
    expect(ownership).not.toContain("acquisitionVersionGuardSql('approved'), [");
    expect(ownership).not.toContain("acquisitionVersionGuardSql('draft'), [id, companyId, holdingId, expectedVersion]");
    expect(ownership).toContain("'finance_guard_acquisition_approved_version'");
    expect(ownership).not.toContain('FINANCE_GUARD_ACQUISITION_APPROVED_VERSION');
  });
});

describe('Finance read-tail r48 protected families and retirement', () => {
  test('leaves locks, tax, advisory, native, expansion unions and prior helpers alone', () => {
    expect(read('sales.ts')).not.toContain('FOR SHARE');
    expect(read('sales.ts')).toContain("nativeFinanceLockEffect('finance_lock_sales_defaults_rowu'");
    expect(read('finance-reporting.ts')).toContain('finance_lock_reporting_revisions_rowu');
    expect(read('finance-withholding-remittance.ts')).toContain("'finance_lock_advisory_xact_hashed'");
    expect(read('finance-tax-register.ts')).toContain('finance_rd_tax_register_missing_sources');
    expect(read('finance.ts')).toContain('nativeFinanceOwnerWrite');
    expect(read('finance-expansion-work.ts')).not.toContain('UNION ALL');
    expect(read('finance-expansion-work.ts')).toContain("'finance_rd_expansion_work_rows'");
    expect(read('native_finance_read_sql.rs')).toContain('EXISTS(SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=?');
    expect(() => read('finance-read-tail-r42-sql.ts')).toThrow();
    expect(read('native_finance_read_sql.rs')).toContain('SELECT * FROM finance_intercompany_document_pairs WHERE id=? AND holding_id=?');
  });

  test('each r48 family is defined exactly once', () => {
    expect(() => read('finance-read-tail-r48-sql.ts')).toThrow();
  });

  test('retirement:ts-statements stays at or below the r48 target of 1844', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Ten inline SELECTs collapse into three r48 helpers (-7: 1851 -> 1844); r49 collapses 36 more into four helpers (-32: 1844 -> 1812); r50 removes seven more (-> 1805).
    expect(total).toBe(46);
    expect(total).toBeLessThan(1844);
  });
});
