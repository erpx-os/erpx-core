import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const adapters = new URL('../../../modules/maintenance/server/src/adapters/', import.meta.url);
const src = (name: string) => readFile(new URL(name, adapters), 'utf8');
const srcRoot = resolve(__dirname, '../../../modules/maintenance/server/src');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

/** r31's Calendar alias-row head is unchanged. The package scoped CTEs and the
 * Work repository reads that shared the head family are now native plans. */
const head = 'SELECT s.*';
const stubFragment = 'SELECT s.*,<OWNER> owner_name';

describe('maintenance read-tail r31 alias-row head reuse', () => {
  it('pins the byte-identical head oracles', () => {
    expect(sha(head)).toBe('32080fa23a93aaa14f929763ee0e5e7be3eb3a2de0748febf96fdaf1e226a9a4');
    expect(sha(stubFragment)).toBe('2a47be030e953fdaa1fe031cee5e9505c6a91265ffc4eb790cf62d9547b8d77f');
  });

  it('retires the TS alias-row and owner-name heads; the calendar read stays native-planned', async () => {
    await expect(src('read-tail-r30-alias-rows.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    await expect(src('record-image-sources.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    const readHead = await src('read_head.rs');
    expect(readHead).toContain('render_alias_rows');
    expect(readHead).toContain('render_record_image');
    await expect(src('maintenance-owner-name.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    const { calendarMaintenanceMaintenanceFacts } =
      await import('../../../modules/maintenance/server/src/adapters/calendar-maintenance-facts');

    // The calendar read now plans through the native registry (kind pinned in
    // native_read_sql.rs, census sha 58dc6028... for the true shape); with no
    // native configuration it fails closed before any local prepare.
    let prepared = '';
    const db = {
      prepare(statement: string) {
        prepared = statement;
        return { bind() { return this; }, all() { return Promise.resolve({ results: [] }); } };
      },
    };
    // Pin the absent-config path deterministically: the harness backfills
    // ERPX_NATIVE_MAINTENANCE_CONFIG from .env.local (multi-Holding), which
    // would otherwise resolve a Holding outside a request scope and fail
    // with WORK_CONTEXT_CHANGED instead of the fail-closed plan error. An
    // explicit empty override wins over the backfill and makes
    // configuration() reject before any target resolution or prepare.
    vi.stubEnv('ERPX_NATIVE_MAINTENANCE_CONFIG', '');
    try {
      await expect(calendarMaintenanceMaintenanceFacts(db as never).read1({
        value1: 'c', value2: null, value3: null, value4: '', value5: 0, value6: 0,
        value7: 'mine', value8: '', value9: null, value10: '', value11: 1,
      })).rejects.toMatchObject({ code: 'NATIVE_MAINTENANCE_PLAN_UNAVAILABLE' });
    } finally { vi.unstubAllEnvs(); }
    expect(prepared).toBe('');
    for (const text of [head]) {
      expect(text).not.toMatch(/INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('keeps one head definition, the calendar caller and no inline alias-qualified head', async () => {
    await expect(src('read-tail-r30-alias-rows.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    const calendar = await src('calendar-maintenance-facts.ts');
    expect((JSON.parse(await src('read-head-sources.json')) as { aliasRows: string }).aliasRows).toBe('SELECT {alias}.*{tail}');
    expect(calendar).toContain('maintenance_rd_calendar_facts_true');
    expect(calendar).toContain('nativeMaintenanceReadAll');
    expect(calendar.match(/SELECT/g)).toBeNull();
    expect(calendar).not.toContain('  SELECT s.*,');
    expect(calendar).not.toContain('LOCK TABLE');
  });

  it('leaves retained locks, native reads and cross-owner consumers untouched', async () => {
    const names = [
      'package-obligations.ts', 'asset-settlement-refs.ts',
      'purchase-sources.ts', 'finance-record-sources.ts',
      'executive-metric-projections.ts', 'work.ts',
    ];
    const texts = await Promise.all(names.map(src));
    expect(texts[0]).toContain('maintenance_rd_package_facts');
    expect(texts[0]).not.toContain('export const factRow=');
    expect(texts[0]).not.toContain('LOCK TABLE');
    expect(texts[1]).not.toContain('settlementRefSource');
    expect(texts[1]).toContain('nativeMaintenanceLockEffect(database,"maintenance_lk_settlement_refs",[])');
    // r23: projection-lookup.ts / read-head-sources.ts retired (zero callers);
    // the row-projection and subquery heads live only in the Rust contract.
    await expect(src('projection-lookup.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    await expect(src('read-head-sources.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    expect(texts[2]).toContain('nativeMaintenanceLockEffect(database,"maintenance_lk_purchase_sources",[])');
    expect(texts[3]).not.toContain('const journalLineSum=');
    expect(texts[3]).toContain('nativeMaintenancePlan("maintenance_rd_finance_journal_sources", [], route)');
    expect(texts[3]).toContain('nativeMaintenanceLockEffect(database,"maintenance_lk_finance_sources",[])');
    expect(texts[4]).toContain('maintenance_rd_exec_metric_asset_downtime_open_default');
    expect(texts[4]).toContain('nativeMaintenancePlan');
    expect(texts[5]).not.toContain('SELECT');
    expect(texts[5]).toContain('maintenance_rd_work_downtime');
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

/** OCW768 next-read-family reconciliation (retire.maintenance.next-read-family):
 * the recorded 16->15 row-projection-head cut and the executive-metric
 * sign-off blocker are both landed at this base. Every maintenance TS read
 * delegates to a native planned kind, the row-projection head lives only in
 * the Rust-owned JSON contract, and all 20 executive-metric kinds are
 * literalized across the TS dispatch, the Rust registry and BIND_COUNTS. */
describe('maintenance next-read-family zero-residual reconciliation', () => {
  it('carries no TS SQL execution site below the recorded 16 baseline', async () => {
    const texts: string[] = [];
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) texts.push(await readFile(p, 'utf8'));
      }
    };
    await walk(srcRoot);
    const joined = texts.join('\n');
    expect(texts.length).toBeGreaterThan(0);
    expect(joined.match(/SELECT/g) ?? []).toHaveLength(0);
    expect(joined.match(/\.prepare\(|\.query\(|\bassertion\(/g) ?? []).toHaveLength(0);
    expect(joined).not.toMatch(/INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|FOR\s+(UPDATE|SHARE)|LOCK\s+TABLE|pg_advisory/i);
  });

  it('retires the row-projection head to the Rust-owned contract only', async () => {
    expect((JSON.parse(await src('read-head-sources.json')) as { projectionHead: string }).projectionHead)
      .toBe('SELECT {fields} FROM ({source}) {alias} {tail}');
    const rust = await src('read_head.rs');
    expect(rust).toContain('pub fn render_projection(');
    expect(rust).toContain('pub fn projection_head()');
    // r23: the TS renderer modules are gone; no TS compose path remains.
    await expect(src('projection-lookup.ts')).rejects.toMatchObject({ code: 'ENOENT' });
    await expect(src('read-head-sources.ts')).rejects.toMatchObject({ code: 'ENOENT' });
  });

  it('plans all 20 executive-metric kinds natively with mirrored bind counts', async () => {
    const executive = await src('executive-metric-projections.ts');
    const plan = await src('native-maintenance-plan.ts');
    const rust = await src('native_read_sql.rs');
    const kinds: Array<[string, number]> = [
      ['maintenance_rd_exec_metric_open_work_orders_open_branch', 5],
      ['maintenance_rd_exec_metric_open_work_orders_open_department', 5],
      ['maintenance_rd_exec_metric_open_work_orders_open_default', 5],
      ['maintenance_rd_exec_metric_open_work_orders_enforced_branch', 8],
      ['maintenance_rd_exec_metric_open_work_orders_enforced_department', 8],
      ['maintenance_rd_exec_metric_open_work_orders_enforced_default', 8],
      ['maintenance_rd_exec_metric_blocked_maintenance_open_branch', 5],
      ['maintenance_rd_exec_metric_blocked_maintenance_open_department', 5],
      ['maintenance_rd_exec_metric_blocked_maintenance_open_default', 5],
      ['maintenance_rd_exec_metric_blocked_maintenance_enforced_branch', 8],
      ['maintenance_rd_exec_metric_blocked_maintenance_enforced_department', 8],
      ['maintenance_rd_exec_metric_blocked_maintenance_enforced_default', 8],
      ['maintenance_rd_exec_metric_asset_downtime_open_asset', 9],
      ['maintenance_rd_exec_metric_asset_downtime_open_branch', 9],
      ['maintenance_rd_exec_metric_asset_downtime_open_department', 9],
      ['maintenance_rd_exec_metric_asset_downtime_open_default', 9],
      ['maintenance_rd_exec_metric_asset_downtime_enforced_asset', 12],
      ['maintenance_rd_exec_metric_asset_downtime_enforced_branch', 12],
      ['maintenance_rd_exec_metric_asset_downtime_enforced_department', 12],
      ['maintenance_rd_exec_metric_asset_downtime_enforced_default', 12],
    ];
    expect(kinds).toHaveLength(20);
    for (const [kind, binds] of kinds) {
      expect(executive).toContain(kind);
      expect(rust).toContain(kind);
      expect(plan).toContain(`'${kind}': ${binds},`);
    }
    expect(executive).toContain('nativeMaintenancePlan(kind, values, a)');
    expect(executive.match(/SELECT/g)).toBeNull();
  });
});
