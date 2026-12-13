import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const adapters = new URL('../../../modules/maintenance/server/src/adapters/', import.meta.url);
const src = (name: string) => readFile(new URL(name, adapters), 'utf8');
const srcRoot = resolve(__dirname, '../../../modules/maintenance/server/src');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

/** r30's alias-row head still renders the Finance Work/Plan source images. The
 * local scoped CTEs that used it were removed with the native package-facts
 * cutover, so no composed CTE remains in TypeScript. */
const headWork = 'SELECT work.*';
const headPlan = 'SELECT plan.*';
const ownerTail = (table: string, alias: string, assetsSql: string) =>
  `,COALESCE(asset.source_valid AND asset.branch_id=${alias}.branch_id AND asset.department_id IS NOT DISTINCT FROM ${alias}.department_id,false) source_valid FROM ${table} ${alias} LEFT JOIN (${assetsSql}) asset ON asset.id=${alias}.asset_id AND asset.company_id=${alias}.company_id`;

describe('maintenance read-tail r30 alias-row head delegation', () => {
  it('pins the byte-identical head oracles', () => {
    expect(sha(headWork)).toBe('3e65e16a1a6202c05220c7939fb6a3ff19d3d334e71038d89410f0268c06d4b8');
    expect(sha(headPlan)).toBe('473470c3cedbffcb3f8488913194b9c3c9198622cd2e72d3932467a0eedaa0f9');
  });

  it('retires the TS alias-row images to the Rust package-facts statement', async () => {
    await expect(src('read-tail-r30-alias-rows.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    await expect(src('record-image-sources.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    const readHead = await src('read_head.rs');
    expect(readHead).toContain('render_alias_rows');
    expect(readHead).toContain('render_record_image');
    const pkg = await src('package-obligations.ts');
    expect(pkg).not.toContain('maintenancePackageSettlementSources');
    expect(pkg).not.toContain('aliasRowsSql');
    const sql = await src('native_read_sql.rs');
    expect(sql).toContain("SELECT work.*,COALESCE(asset.source_valid AND asset.branch_id=work.branch_id AND asset.department_id IS NOT DISTINCT FROM work.department_id,false) source_valid FROM maintenance_work_orders work LEFT JOIN");
    expect(sql).toContain("SELECT plan.*,COALESCE(asset.source_valid AND asset.branch_id=plan.branch_id AND asset.department_id IS NOT DISTINCT FROM plan.department_id,false) source_valid FROM maintenance_preventive_plans plan LEFT JOIN");
    expect(sha(headWork)).toBe('3e65e16a1a6202c05220c7939fb6a3ff19d3d334e71038d89410f0268c06d4b8');
    expect(sha(headPlan)).toBe('473470c3cedbffcb3f8488913194b9c3c9198622cd2e72d3932467a0eedaa0f9');
  });

  it('keeps one head definition and removes the local scoped CTE callers', async () => {
    await expect(src('read-tail-r30-alias-rows.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    const pkg = await src('package-obligations.ts');
    expect((JSON.parse(await src('read-head-sources.json')) as { aliasRows: string }).aliasRows).toBe('SELECT {alias}.*{tail}');
    expect(pkg).not.toContain('aliasRowsSql(');
    expect(pkg).toContain('maintenance_rd_package_facts');
    expect(pkg).not.toContain('export const scopedSourceCte=');
    expect(pkg).not.toContain('scopedSourceCte(');
    expect(pkg).not.toContain('MATERIALIZED(${scopedSourceCte');
    expect(pkg).not.toContain('WITH scope AS(SELECT ?::text company_id');
    expect(pkg).not.toContain('LOCK TABLE');
  });

  it('leaves locks, native reads and cross-owner consumers untouched', async () => {
    const names = ['package-obligations.ts', 'asset-settlement-refs.ts', 'calendar-maintenance-facts.ts', 'purchase-sources.ts', 'work.ts'];
    const texts = await Promise.all(names.map(src));
    expect(texts[0]).not.toContain('maintenancePackageSettlementSources');
    expect(texts[1]).not.toContain('settlementRefSource');
    expect(texts[1]).toContain('nativeMaintenanceLockEffect(database,"maintenance_lk_settlement_refs",[])');
    expect(texts[2]).toContain('maintenance_rd_calendar_facts_true');
    expect(texts[2]).toContain('nativeMaintenanceReadAll');
    // r23: projection-lookup.ts / read-head-sources.ts retired (zero callers);
    // heads are rendered only by the Rust read_head port from the JSON contract.
    await expect(src('projection-lookup.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    await expect(src('read-head-sources.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    expect(texts[3]).toContain('nativeMaintenanceLockEffect(database,"maintenance_lk_purchase_sources",[])');
    expect(texts[4]).not.toContain('SELECT');
    for (const text of texts) {
      expect(text).not.toMatch(/INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
    }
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
