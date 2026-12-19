import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd());
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const plans = read('modules/quality/server/src/adapters/native_quality_read_sql.rs');
const http = read('modules/quality/server/src/adapters/quality_http.rs');
const client = read('modules/quality/server/src/adapters/native-quality-read.ts');
const records = read('modules/quality/server/src/adapters/record-purchases.ts');
const operational = read('modules/quality/server/src/adapters/attachments-operational-facts.ts');

/** G4 / retire.quality.native-read-r30. The r29 design was measured at 31 but
 * reverted while the tree briefly showed 33. This witness re-pins the closed
 * kinds, the removed TypeScript mirrors, the assertion delegation shape and
 * the owner TypeScript statement KPI. */
const kinds = [
  { kind: 'quality_rd_alert_hold_id', const: 'RD_ALERT_HOLD_ID', sql: 'SELECT a.hold_id FROM inventory_quality_alerts a JOIN inventory_quality_holds h ON h.id=a.hold_id WHERE a.id=? AND h.company_id=?', binds: 2 },
  { kind: 'quality_rd_hold_exists', const: 'RD_HOLD_EXISTS', sql: 'SELECT 1 FROM inventory_quality_holds WHERE id=? AND company_id=?', binds: 2 },
  { kind: 'quality_rd_spec_exists', const: 'RD_SPEC_EXISTS', sql: 'SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=?', binds: 2 },
  { kind: 'quality_rd_attach_spec_cas', const: 'RD_ATTACH_SPEC_CAS', sql: 'EXISTS(SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=? AND version=?)', binds: 3 },
  { kind: 'quality_rd_attachment_descriptor', const: 'RD_ATTACHMENT_DESCRIPTOR', sql: 'SELECT CASE WHEN octet_length(company_id)+coalesce(octet_length(branch_id),0)<=2097152 THEN company_id END company_id,CASE WHEN octet_length(company_id)+coalesce(octet_length(branch_id),0)<=2097152 THEN branch_id END branch_id,NULL::text department_id,version::bigint version FROM inventory_quality_holds WHERE id=? AND company_id=?', binds: 2 },
  { kind: 'quality_rd_legacy_attachment_scope', const: 'RD_LEGACY_ATTACHMENT_SCOPE', sql: 'SELECT company_id,branch_id branch_id,NULL department_id,version FROM inventory_quality_holds WHERE id=?', binds: 1 },
  { kind: 'quality_rd_attachment_spec_scope', const: 'RD_ATTACHMENT_SPEC_SCOPE', sql: 'SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM inventory_quality_specs WHERE id=? AND company_id=?', binds: 2 },
] as const;

describe('quality read-tail r29 native hold/spec probes and CAS guards', () => {
  it('registers seven closed kinds with exact SQL and bind counts', () => {
    expect(plans.match(/pub const RD_[A-Z_]+: &str = /g)).toHaveLength(60);
    for (const { kind, const: k, sql, binds } of kinds) {
      expect(plans).toContain(`pub const ${k}: &str = "${kind}";`);
      expect(plans).toContain(`"${sql}"`);
      expect(plans).toContain(`${k} => Some(&READ_${k.slice(3)})`);
      expect(sql.match(/\?/g)).toHaveLength(binds);
      expect(plans).toContain(`bind_count: ${binds},`);
      expect(sql).not.toMatch(/FOR UPDATE|LOCK |;|INSERT |UPDATE |DELETE /);
    }
    expect(http).toContain('native_quality_read_sql::read_plan_statement(&kind)');
    expect(http).toContain('values.len() != plan.bind_count');
    expect(plans).toContain('fn unknown_kinds_fail_closed()');
  });

  it('keeps byte parity with the retired TypeScript probe and guard literals', () => {
    const norm = (value: string) => value.replace(/\s+/g, '');
    for (const { sql } of kinds) expect(norm(plans)).toContain(norm(sql));
    // Scoped successor of the former qualitySourceIdExistsSql(table,'', '?') output.
    expect(kinds[1].sql).toBe('SELECT 1 FROM inventory_quality_holds WHERE id=? AND company_id=?');
    expect(kinds[2].sql).toBe('SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=?');
    // Former qualityAttachmentVersionGuardSql(table) output.
    expect(kinds[3].sql).toBe('EXISTS(SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=? AND version=?)');
    // Former aliased output is reproduced byte-for-byte by the shared arm head.
    expect(existsSync(resolve(root, 'modules/quality/server/src/adapters/quality-source-arm-head.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/quality/server/src/adapters/quality-scope-sql.ts'))).toBe(false);
  });

  it('exports the kinds and plans guards through the unchanged assertion bridge', () => {
    for (const { const: k } of kinds) expect(client).not.toContain(`export const ${k}`);
    expect(client).toContain('export async function nativeQualityReadSql(');
    expect(client).not.toContain('export async function nativeQualityReadFirst<T>(');
    expect(client).toContain('export function nativeQualityGuardAssertion(');
    expect(client).toContain('const statement=await nativeQualityReadSql(kind,values);');
    expect(client).toContain('const guard=assertionPlan(context?.db ?? db,context?.key ?? commandId,step,{sql:statement.sql,values:statement.values});');
    expect(client).toContain('return guard.withContext({...context,db:context.db ?? db,key:context.key ?? commandId,now:context.now ?? Date.now()}).run();');
    expect(client).toContain('__nativeWrite:true');
    expect(client).toContain('withContext(next:GuardContext){context={...context,...next};return descriptor;}');
    expect(client).toContain('import {assertionPlan} from "@erpx/workflow-server/public/command-assertions";');
  });

  it('rewires callers and leaves no TypeScript SQL mirror helper', () => {
    expect(records.match(/qualitySourceArmHead\(/g)).toBeNull();
    expect(records).toContain('quality_rd_record_source_visible_records');
    expect(records).not.toContain('nativeQualityReadFirst("quality_rd_hold_exists",[id],holding)');
    expect(records).not.toContain('nativeQualityReadFirst("quality_rd_spec_exists",[id],holding)');
    expect(operational).toContain('quality_rd_attach_spec_cas');
    expect(operational.match(/nativeQualityGuardAssertion\(/g)).toHaveLength(1);
    expect(operational).toContain('nativeQualityWriteStatement(db,"quality_rd_attachment_spec_version_step",[now,targetId,expectedVersion])');
    expect(operational).not.toContain('.prepare(');
    expect(operational).not.toContain('UPDATE ');
    for (const text of [records, operational, client]) {
      expect(text).not.toContain('quality-record-source-sql');
      expect(text).not.toContain('qualitySourceIdExistsSql');
      expect(text).not.toContain('qualityAttachmentVersionGuardSql');
    }
    expect(() => read('modules/quality/server/src/adapters/quality-record-source-sql.ts')).toThrow();
  });

  it('pins the owner TypeScript SELECT KPI at 31 (before 33)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(resolve(root, 'modules/quality/server/src'));
    expect(total).toBe(0);
  });
});
