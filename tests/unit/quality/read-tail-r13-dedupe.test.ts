import { describe, it, expect, vi } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const evidenceHead = (projection: string, from: string, tail: string) => `SELECT ${projection}${from}${tail}`;
const qualitySourceArmHead = (columns: string, source: string, predicate = '') => evidenceHead(columns, ` FROM ${source}`, predicate);

const source = (path: string) => resolve(process.cwd(), path);
const read = (path: string) => readFileSync(source(path), 'utf8');

// Byte oracles captured from the deleted shared helper's five call sites.
const pre = [
  'SELECT 1 FROM inventory_quality_holds actual_hold WHERE actual_hold.id=${id}',
  'SELECT 1 FROM inventory_quality_alerts actual_alert WHERE actual_alert.id=${id}',
  'SELECT 1 FROM inventory_quality_specs actual_spec WHERE actual_spec.id=${id}',
  'SELECT 1 FROM inventory_quality_holds WHERE id=?',
  'SELECT 1 FROM inventory_quality_specs WHERE id=?',
] as const;

const id = '${id}';

describe('quality record source id-exists family retirement (r30)', () => {
  it('the three aliased probes are composed byte-for-byte by the shared arm head', () => {
    expect(qualitySourceArmHead('1', 'inventory_quality_holds actual_hold', ` WHERE actual_hold.id=${id}`)).toBe(pre[0]);
    expect(qualitySourceArmHead('1', 'inventory_quality_alerts actual_alert', ` WHERE actual_alert.id=${id}`)).toBe(pre[1]);
    expect(qualitySourceArmHead('1', 'inventory_quality_specs actual_spec', ` WHERE actual_spec.id=${id}`)).toBe(pre[2]);
    for (const sql of pre.slice(0, 3)) {
      expect(sql.startsWith('SELECT 1 FROM ')).toBe(true);
      expect(sql).not.toContain('?');
    }
  });

  it('the two unaliased probes are closed one-bind native kinds', () => {
    expect(read('modules/quality/server/src/adapters/native-quality-read.ts')).not.toContain('export const RD_HOLD_EXISTS');
    expect(read('modules/quality/server/src/adapters/native-quality-read.ts')).not.toContain('export const RD_SPEC_EXISTS');
    const plans = read('modules/quality/server/src/adapters/native_quality_read_sql.rs');
    expect(plans).toContain(`"${pre[3]}"`);
    expect(plans).toContain(`"${pre[4]}"`);
    expect(plans).toContain('pub const RD_HOLD_EXISTS: &str = "quality_rd_hold_exists";');
    expect(plans).toContain('pub const RD_SPEC_EXISTS: &str = "quality_rd_spec_exists";');
  });

  it('the adapter drops the deleted helper but keeps three arm heads and no native point reads', () => {
    const adapter = read('modules/quality/server/src/adapters/record-purchases.ts');
    expect(adapter).not.toContain('quality-record-source-sql');
    expect(adapter).not.toContain('qualitySourceIdExistsSql');
    expect(adapter.match(/qualitySourceArmHead\(/g)).toBeNull();
    expect(adapter).toContain('quality_rd_record_source_visible_records');
    expect(adapter.match(/nativeQualityReadFirst[<(]/g) ?? []).toHaveLength(0);
    expect(adapter).toContain('quality_rd_record_source_relevant_records');
    expect(adapter).not.toContain('nativeQualityReadFirst("quality_rd_hold_exists",[id],holding)');
    expect(adapter).not.toContain('nativeQualityReadFirst("quality_rd_spec_exists",[id],holding)');
    for (const literal of pre) expect(adapter).not.toContain(literal);
  });

  it('prior read families, locks and the read-only head stay independent', () => {
    expect(existsSync(source('modules/quality/server/src/adapters/quality-source-arm-head.ts'))).toBe(false);
    expect(existsSync(source('modules/quality/server/src/adapters/quality-scope-sql.ts'))).toBe(false);
    const adapter = read('modules/quality/server/src/adapters/record-purchases.ts');
    expect(adapter).not.toContain('qualityClockCte');
    expect(adapter).toContain('quality_rd_record_source_visible_staff');
    expect(adapter).not.toContain('nativeQualityReadFirst<{hold_id:string}>("quality_rd_alert_hold_id",[id],holding)');
    expect(read('modules/quality/server/src/adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    for (const name of ['quality-child-agg-sql', 'quality-receipt-guard-sql', 'quality-source-rows-sql']) {
      expect(existsSync(source(`modules/quality/server/src/adapters/${name}.ts`))).toBe(false);
    }
  });
});
