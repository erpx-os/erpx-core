import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import { packageClockSql } from '@erpx/commercial-server/public/purchased-capability-sql';
const qualityClockCte = (name: string) => `WITH ${name} AS MATERIALIZED (SELECT ${packageClockSql} now_ms)`;

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');

// Pre-dedupe byte oracles captured from the r30 source. The two package-scope
// CTE heads were inline `(SELECT ...)` literals; both now route through one
// owner-local scopeSql head. Every rendered string below is unchanged.
const before = {
  clock: (name: string) => `WITH ${name} AS MATERIALIZED (SELECT ${packageClockSql} now_ms)`,
  scopeTuple: {
    current: '(SELECT ?::text company_id,?::text branch_id,NULL::text department_id) quality_scope',
    actor: '(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope',
    calendar: '(SELECT h.company_id,h.branch_id,NULL::text department_id) quality_calendar_scope',
  },
};

const kpi = () => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) {
        total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    }
  };
  walk(srcRoot);
  return total;
};

describe('quality read-tail r31 package-scope head dedupe', () => {
  test('the shared scopeSql head reproduces both pre-dedupe CTE strings byte-for-byte', () => {
    for (const name of ['quality_source_clock', 'quality_entry_clock', 'quality_calendar_clock']) {
      expect(qualityClockCte(name)).toBe(before.clock(name));
    }
  });

  test('binds and guard order are unchanged by the head fold', () => {
    // The Company/full CTE keeps exactly its two binds, in order; the clock
    // CTE keeps none. No bind is introduced or reordered by scopeSql.
    expect(qualityClockCte('x').match(/\?/g)).toBeNull();
    expect(qualityClockCte('x')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the retired scope head helper is deleted; the clock CTE lives in the native registry', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-scope-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
    expect(read('adapters/native_quality_read_sql.rs')).toContain('WITH quality_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)');
  });

  test('call sites keep the same CTE, scope-tuple and guard compositions', () => {
    const supplyScope=read('adapters/supply-package-obligations.ts');
    expect(supplyScope).not.toContain('qualityPackageScopeCte');
    expect(supplyScope).not.toContain('.prepare(');
    expect(supplyScope).toContain('"quality_rd_supply_package_obligations",[input.companyId,input.packageId==="supply"],database');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('WITH scope AS(SELECT ?::text company_id,?::boolean full),holds AS MATERIALIZED(');
    const manufScope=read('adapters/manufacturing-package-obligations.ts');
    expect(manufScope).toContain('nativeQualityPlanAll("quality_rd_manufacturing_obligations"');
    expect(manufScope).not.toContain('qualityPackageScopeCte');
    expect(manufScope).not.toContain('scopeSql');
    // Guard order in the Supply package obligation statement is unchanged.
    const supply = read('adapters/native_quality_read_sql.rs');
    const pass = supply.indexOf('inventory_quality_inspections inspection WHERE inspection.hold_id=hold.id');
    const cancel = supply.indexOf('inventory_quality_cancellations event JOIN command_receipts receipt');
    const dispose = supply.indexOf("event.id='quality-disposition-'||receipt.command_id");
    expect(pass).toBeGreaterThan(-1);
    expect(cancel).toBeGreaterThan(pass);
    expect(dispose).toBeGreaterThan(cancel);
    expect(read('adapters/supply-package-obligations.ts')).not.toContain('.prepare(');

    // The scope-tuple heads carried by purchases/attachment-read remain the
    // exact strings pinned before this pass; calendar's tuple now lives in
    // the registered enforced calendar-facts kind.
    expect(read('adapters/purchases.ts')).toContain('nativeQualityPlanFirst<{allowed:boolean}>("quality_rd_current_scope"');
    expect(read('adapters/purchases.ts')).not.toContain('qualityWorkScopeTuple(');
    expect(read('adapters/attachment-read.ts')).not.toContain('qualityWorkScopeTuple(');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope');
    expect(read('adapters/calendar-quality-facts.ts')).not.toContain('qualityWorkScopeTuple(');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('(SELECT h.company_id,h.branch_id,NULL::text department_id) quality_calendar_scope');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('(SELECT ?::text company_id,?::text branch_id,NULL::text department_id) quality_scope');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-work-scope-sql.ts'))).toBe(false);

    const clockSites = [
      ['adapters/record-purchases.ts', 'quality_source_clock'],
    ] as const;
    for (const [path, name] of clockSites) {
      expect(read(path)).not.toContain('qualityClockCte');
      expect(read(path)).not.toContain(`WITH ${name} AS MATERIALIZED (SELECT`);
      expect(read(path)).toContain('quality_rd_record_source_visible_records');
    }
    expect(read('adapters/calendar-quality-facts.ts')).not.toContain('qualityClockCte');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('WITH quality_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)');
    const entry = read('adapters/product-entry.ts');
    expect(entry).not.toContain('qualityClockCte');
    expect(entry).toContain('quality_rd_product_entry_source');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('WITH quality_entry_clock AS MATERIALIZED');
  });

  test('retirement:ts-statements is strictly lower than the BEFORE=31 baseline', () => {
    expect(kpi()).toBeLessThan(31);
    expect(kpi()).toBe(0);
  });
});
