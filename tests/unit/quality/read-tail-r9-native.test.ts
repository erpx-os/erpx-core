import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd());
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const srcRoot = resolve(root, 'modules/quality/server/src');

const plans = read('modules/quality/server/src/adapters/native_quality_read_sql.rs');
const records = read('modules/quality/server/src/adapters/record-purchases.ts');

/** G4 / retire.quality.read-tail-r9: the record-source scope fragments leave
 * TypeScript. The owner registry plans the three surface visible fragments
 * (staff notifications, inbox events, workspace records) plus the three
 * relevant fragments (records, staff, inbox) as closed kinds; the caller
 * keeps only the {where,args} contract and the enforcement mode. */
describe('quality read-tail r9 native record-source scope fragments', () => {
  it('registers six closed kinds with exact bind counts and surface references', () => {
    for (const [kind, k] of [
      ['quality_rd_record_source_visible_staff', 'RD_RECORD_SOURCE_VISIBLE_STAFF'],
      ['quality_rd_record_source_visible_inbox', 'RD_RECORD_SOURCE_VISIBLE_INBOX'],
      ['quality_rd_record_source_visible_records', 'RD_RECORD_SOURCE_VISIBLE_RECORDS'],
      ['quality_rd_record_source_relevant_records', 'RD_RECORD_SOURCE_RELEVANT_RECORDS'],
      ['quality_rd_record_source_relevant_staff', 'RD_RECORD_SOURCE_RELEVANT_STAFF'],
      ['quality_rd_record_source_relevant_inbox', 'RD_RECORD_SOURCE_RELEVANT_INBOX'],
    ] as const) {
      expect(plans).toContain(`"${kind}"`);
      expect(plans).toContain(`${k} => Some(&READ_${k.slice(3)})`);
    }
    expect(plans).toContain('macro_rules! record_source_visible_sql');
    expect(plans).toContain('quality_source.id=staff_notifications.record_id AND quality_source.company_id=staff_notifications.company_id');
    expect(plans).toContain('quality_source.id=e.source_id AND quality_source.company_id=e.company_id');
    expect(plans).toContain('quality_source.id=workspace_records.id AND quality_source.company_id=workspace_records.company_id');
    expect(plans).toContain('WITH quality_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)');
    expect(plans).toContain('277b90a0eb5f9572e4ee1113a9a79164bbbe1da652081a2fa330e39d91e06441');
    expect(plans).toContain('6bfe776725716a1a82d50cde1eb7640ea67e8cef9d29a2c124c37ff560529967');
    expect(plans).toContain('34fd6d3012b5d849a36f5b1a59af783b171f3df9e3e753c2f9c9e747a3b6be16');
    expect(plans).toContain('f8de6e73ff0707f1293a2666674a2141603d9ec981b2ce099e2b212769fd6583');
    expect(plans).toContain('e9c9e10423c5e97022df815a3a71d9064e87773e740441abaf91ff405b2c1713');
    expect(plans).toContain('2d22193ab1a1d3e74ee286f449a052ca7ae6614ba938c3316977e00cf888e79e');
    expect(plans).toContain('fn record_source_scope_fragments_are_exact()');
    const data = plans.slice(plans.indexOf('pub fn data_statement('), plans.indexOf('#[cfg(test)]'));
    expect(data).not.toContain('RD_RECORD_SOURCE');
  });

  it('rewires the scope reader through planned fragments with the unchanged bind order', () => {
    expect(records).toContain('nativeQualityReadSql("quality_rd_record_source_relevant_records",[])');
    expect(records).toContain('nativeQualityReadSql("quality_rd_record_source_relevant_staff",[])');
    expect(records).toContain('nativeQualityReadSql("quality_rd_record_source_relevant_inbox",[])');
    expect(records).toContain('"quality_rd_record_source_visible_staff"');
    expect(records).toContain('"quality_rd_record_source_visible_inbox"');
    expect(records).toContain('"quality_rd_record_source_visible_records"');
    expect(records).toContain('[actor.branchId,actor.branchId,actor.assignmentId,actor.userId,actor.role]');
    expect(records).toContain('(NOT (${relevant}) OR ${visible.sql})');
    expect(records).toContain('where:`NOT (${relevant})`');
    expect(records).not.toContain("IN ('quality_hold','inventory_quality_hold','quality_alert','inventory_quality_alert','inventory_quality_spec')");
    expect(records).not.toContain('staff_notifications.record_type');
    expect(records).not.toContain('e.source_type');
    for (const retired of ['qualitySourceArmHead', 'qualityClockCte', 'withScopeSql', 'quality-scope-sql', 'quality-source-arm-head', 'qualitySourcePurchasePredicate', 'assignmentReadSql', 'purchasedCapabilityPredicate', 'qualityPurchaseSourceRows', 'evidenceHead']) {
      expect(records).not.toContain(retired);
    }
  });

  it('deletes the replaced helper modules and their package export', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-scope-sql.ts'))).toBe(false);
    expect(read('modules/quality/server/package.json')).not.toContain('quality-scope-sql');
    // Retired in fam3 (R8W496): purchase-source rows plan through the Rust
    // kind and no TS head remains.
    expect(read('modules/quality/server/src/adapters/purchase-sources.ts')).not.toContain('export const qualityPurchaseSourceRows=');
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
  });

  it('pins the owner TypeScript SELECT KPI at 1', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
  });
});
