import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const adapters = new URL('../../../modules/maintenance/server/src/adapters/', import.meta.url);
const src = (name: string) => readFile(new URL(name, adapters), 'utf8');
const srcRoot = resolve(__dirname, '../../../modules/maintenance/server/src');

/** r28's fact-row delegate is superseded by the native package-facts plan. The
 * public Work/Plan source images remain for Finance, while the local UNION and
 * its fact-row head no longer live in the TypeScript read tail. */
describe('maintenance read-tail r28 native facts cutover', () => {
  it('retires the TS source images to the Rust package-facts statement', async () => {
    const pkg = await src('package-obligations.ts');
    expect(pkg).not.toContain('maintenancePackageSettlementSources');
    const sql = await src('native_read_sql.rs');
    expect(sql).toContain("SELECT work.*,COALESCE(asset.source_valid AND asset.branch_id=work.branch_id AND asset.department_id IS NOT DISTINCT FROM work.department_id,false) source_valid FROM maintenance_work_orders work LEFT JOIN");
    expect(sql).toContain("SELECT plan.*,COALESCE(asset.source_valid AND asset.branch_id=plan.branch_id AND asset.department_id IS NOT DISTINCT FROM plan.department_id,false) source_valid FROM maintenance_preventive_plans plan LEFT JOIN");
    expect(sql).toContain('maintenance_preventive_occurrences');
    expect(sql).toContain('maintenance_work_events');
  });

  it('removes the local facts UNION and delegates the read and lock to native kinds', async () => {
    const source = await src('package-obligations.ts');
    expect(source).toContain('maintenance_rd_package_facts');
    expect(source).toContain('executeNativeAll');
    expect(source).toContain('maintenancePlan');
    expect(source).toContain('maintenance_lk_package_sources');
    expect(source).toContain('executeNativeRun');
    expect(source).not.toContain('export const factRow=');
    expect(source).not.toContain('export const scopedSourceCte=');
    expect(source).not.toContain('factRow(');
    expect(source).not.toContain('WITH scope AS(SELECT ?::text company_id');
    expect(source).not.toContain('LOCK TABLE');
    expect(source).not.toMatch(/INSERT\s+INTO|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
  });

  it('leaves the retained cross-owner builders and Work repository native', async () => {
    const names = ['asset-settlement-refs.ts', 'work.ts', 'purchase-sources.ts', 'finance-record-sources.ts'];
    const texts = await Promise.all(names.map(src));
    expect(texts[0]).not.toContain('settlementRefSource');
    expect(texts[0]).toContain('maintenanceLockEffect(database,"maintenance_lk_settlement_refs",[])');
    expect(texts[1]).not.toContain('SELECT');
    expect(texts[1]).toContain('maintenance_rd_work_items');
    expect(texts[2]).toContain('maintenanceLockEffect(database,"maintenance_lk_purchase_sources",[])');
    expect(texts[3]).toContain('maintenanceLockEffect(database,"maintenance_lk_finance_sources",[])');
    // r23: the last TS head renderer (projection-lookup.ts) and its contract
    // loader (read-head-sources.ts) are retired with zero production callers;
    // the Rust read_head port owns the JSON contract templates.
    await expect(src('projection-lookup.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    await expect(src('read-head-sources.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    const readHead = await src('read_head.rs');
    expect(readHead).toContain('pub fn render_subquery(body: &str)');
  });

  it('retirement:ts-statements stays strictly below the pre-cutover baseline', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(18);
  });
});
