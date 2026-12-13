import { describe, it, expect } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
const src = (path: string) => resolve(process.cwd(), path);
const literal = /SELECT hold_id FROM inventory_quality_alerts WHERE id=\?/g;

describe('quality alert hold id lookup dedupe', () => {
  it('owns no TypeScript SELECT; the statement lives in the native owner registry', () => {
    const purchases = readFileSync(src('modules/quality/server/src/adapters/purchases.ts'), 'utf8');
    const record = readFileSync(src('modules/quality/server/src/adapters/record-purchases.ts'), 'utf8');
    const plans = readFileSync(src('modules/quality/server/src/adapters/native_quality_read_sql.rs'), 'utf8');
    expect(purchases.match(literal) ?? []).toHaveLength(0);
    expect(record.match(literal) ?? []).toHaveLength(0);
    expect(plans.match(literal) ?? []).toHaveLength(1);
  });

  it('retires the orphaned transaction-plan lookup and keeps the committed owner lookup', () => {
    const purchases = readFileSync(src('modules/quality/server/src/adapters/purchases.ts'), 'utf8');
    const record = readFileSync(src('modules/quality/server/src/adapters/record-purchases.ts'), 'utf8');
    expect(purchases).not.toContain('RD_ALERT_HOLD_ID');
    expect(purchases).not.toContain('qualityAlertHoldId');
    expect(record).not.toContain('nativeQualityReadFirst<{hold_id:string}>("quality_rd_alert_hold_id",[id],holding)');
    expect(record).not.toContain('qualityAlertHoldId(database,id)');
  });

});
