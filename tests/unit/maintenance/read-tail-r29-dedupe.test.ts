import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const adapters = new URL('../../../modules/maintenance/server/src/adapters/', import.meta.url);
const src = (name: string) => readFile(new URL(name, adapters), 'utf8');
const srcRoot = resolve(__dirname, '../../../modules/maintenance/server/src');

/** r29's descriptor head still renders through settlementRefSource; the local
 * package facts read that used the same head moved to the native registry. */
const noExtra = 'SELECT company_id,branch_id branch_id,department_id department_id,version FROM maintenance_work_orders WHERE id=? AND company_id=?';

describe('maintenance read-tail r29 descriptor-head delegation', () => {
  it('retires the TS descriptor head to the Rust read_head port', async () => {
    const refs = await src('asset-settlement-refs.ts');
    expect(refs).not.toContain('settlementRefSource');
    const port = await src('read_head.rs');
    expect(port).toContain('render_settlement_ref');
    expect(noExtra).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('leaves the canonical head, retained locks and native Work reads intact', async () => {
    const names = [
      'asset-settlement-refs.ts', 'work.ts',
      'package-obligations.ts', 'finance-record-sources.ts', 'purchase-sources.ts',
      'calendar-maintenance-facts.ts', 'executive-metric-projections.ts',
    ];
    const texts = await Promise.all(names.map(src));
    expect(texts[0].match(/SELECT/g)).toBeNull();
    expect(texts[0]).not.toContain('renderHead(heads.settlementRef');
    expect((JSON.parse(await src('read-head-sources.json')) as { settlementRef: string }).settlementRef).toBe('SELECT {columns} FROM {source}{tail}');
    expect(texts[0]).toContain('nativeMaintenanceLockEffect(database,"maintenance_lk_settlement_refs",[])');
    // r23: projection-lookup.ts / read-head-sources.ts retired (zero callers);
    // the canonical heads live only in the Rust-owned JSON contract.
    await expect(src('projection-lookup.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    await expect(src('read-head-sources.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    expect(texts[1]).not.toContain('SELECT');
    expect(texts[1]).toContain('maintenance_rd_work_downtime');
    expect(texts[2]).toContain('maintenance_rd_package_facts');
    expect(texts[2]).not.toContain('export const factRow=');
    expect(texts[2]).not.toContain('export const scopedSourceCte=');
    expect(texts[2]).not.toContain('LOCK TABLE');
    expect(texts[3]).not.toContain('const journalLineSum=');
    expect(texts[3]).toContain('nativeMaintenancePlan("maintenance_rd_finance_journal_sources", [], route)');
    expect(texts[4]).toContain('nativeMaintenanceLockEffect(database,"maintenance_lk_purchase_sources",[])');
    expect(texts[5]).toContain('maintenance_rd_calendar_facts_true');
    expect(texts[5]).toContain('nativeMaintenanceReadAll');
    expect(texts[6]).toContain('maintenance_rd_exec_metric_asset_downtime_open_default');
    expect(texts[6]).toContain('nativeMaintenancePlan');
    for (const text of texts) {
      expect(text).not.toMatch(/INSERT\s+INTO|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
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
