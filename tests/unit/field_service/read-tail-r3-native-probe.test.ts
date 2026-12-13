import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/field-service/server/src');
const repo = resolve(srcRoot, '../../../..');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const readRepo = (path: string) => readFileSync(resolve(repo, path), 'utf8');
const exists = (path: string) => existsSync(resolve(srcRoot, path));
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const probes = JSON.parse(read('adapters/record-probe-sources.json')) as {
  sourceReadScopeProbe: string;
  workspaceRecordProbe: string;
};

// Byte oracles captured from the retired r3 TypeScript literals in
// `record-purchases.ts` before the native-owner contract cutover.
const IDS = 'SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders';
const BEFORE = {
  sourceReadScopeProbe: `SELECT 1 FROM (${IDS}) native_field_record WHERE native_field_record.id=workspace_records.id`,
  workspaceRecordProbe: `SELECT 1 FROM (${IDS}) native_field_record WHERE id=?`,
} as const;

// Post-deletion truth (w345/w351, r6 re-pin; step-8 Set A): the TS adapter
// and every other .ts file under field-service/server/src are deleted. The
// probe JSON + Rust binding remain the owner contract. In TS,
// native-records-operation.ts (records.ts is a 2-line shim re-exporting it)
// retains only the search-references field scope; the row-read require
// chain (incl. the Field guard) is deleted, so the point-read guard is
// Rust-owned (composition field_record_gate over the probe kind in
// field_service_record_scope.rs, byte-identical to the probe JSON) and the
// single row read passes the actor context to the native kinds.
const RECORDS = 'modules/records/server/src/adapters/native-records-operation.ts';
const RECORDS_SHIM = 'modules/records/server/src/adapters/records.ts';
const METRICS = 'platform/runtime/server/src/adapters/executive/metrics.ts';

describe('field_service read-tail r3 native record probe', () => {
  test('native JSON contract keeps the exact retired probe statements', () => {
    expect(probes.sourceReadScopeProbe).toBe(BEFORE.sourceReadScopeProbe);
    expect(probes.workspaceRecordProbe).toBe(BEFORE.workspaceRecordProbe);
    expect(sha(probes.sourceReadScopeProbe)).toBe('79c64976f6e5d07073d8053d10924015cfc6f81779d936ead86b33ebcef17eea');
    expect(Object.keys(probes)).toEqual(['sourceReadScopeProbe', 'workspaceRecordProbe']);
    for (const sql of Object.values(probes)) {
      expect(sql).toContain('native_field_record');
      expect(sql).not.toMatch(/;|FOR (UPDATE|SHARE)|INSERT INTO|DELETE FROM/i);
    }
    expect(probes.workspaceRecordProbe.match(/\?/g)).toHaveLength(1);
    expect(read('adapters/record_probe.rs')).toContain('include_str!("record-probe-sources.json")');
  });

  test('retired TS adapter stays deleted; records successor owns scope and guard', () => {
    expect(exists('adapters/record-purchases.ts')).toBe(false);
    expect(exists('public/record-purchases.ts')).toBe(false);
    const records = readRepo(RECORDS);
    const shim = readRepo(RECORDS_SHIM);
    expect(shim).toContain("export { getRecord, searchReferences } from './native-records-operation';");
    expect(shim).not.toContain('function fieldServiceSourceReadScope(');
    expect(records).toContain('function fieldServiceSourceReadScope(');
    // Step-8 Set A: the TS Field point-read guard and its probe kind are
    // gone from the operation file; the Rust scope (pinned below) owns
    // the probe kind and the composition gate owns the guard.
    expect(records).not.toContain('function requireFieldServiceWorkspaceRecordRead(');
    expect(records).not.toContain('requireFieldServiceWorkspaceRecordRead(');
    expect(records).not.toContain("'records_rd_field_workspace_record_probe'");
    expect(records).toContain("nativeRecordsFieldServiceSourceFragment('records_frag_field_service_source_records', [], actor.companyId)");
    // Retained row-read positives: unchanged row kinds and the actor
    // context carried by the single native row read. F1: the finance
    // history gate is Rust-owned, so no TS finance require survives.
    expect(records).not.toContain('requireFinanceWorkspaceHistory');
    for (const kind of ['records_rd_workspace_record_department', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_company']) expect(records).toContain(kind);
    expect(records).toContain("nativeRecordsReadFirst<RecordRow>(kind,[moduleId,id,...args],selection.companyId,database,undefined,actor?{userId:actor.userId,assignmentId:actor.assignmentId,");
    expect(records).not.toContain(`"(workspace_records.module_id<>'field_service')"`);
    const scope = readRepo('modules/records/server/src/adapters/field_service_record_scope.rs');
    expect(scope).toContain('pub const FRAG_FIELD_SERVICE_SOURCE_RECORDS: &str = "records_frag_field_service_source_records";');
    expect(scope).toContain('pub const RD_FIELD_WORKSPACE_RECORD_PROBE: &str = "records_rd_field_workspace_record_probe";');
    expect(scope).toContain('FIELD_SERVICE_SOURCE_FRAGMENT_SQL');
    expect(scope).toContain("(workspace_records.module_id<>'field_service' AND NOT EXISTS(SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE native_field_record.id=workspace_records.id))");
    // Byte parity: Records Rust scope carries both owner probe statements verbatim.
    for (const sql of Object.values(probes)) expect(scope).toContain(sql);
    // The fail-closed native-unit error left the operation file with the
    // guard; its TS successor is the source-record policy port, and the
    // composition gate fails native modules closed the same way.
    expect(records).not.toContain('FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED');
    const policy = readRepo('modules/records/server/src/adapters/source-record-policy.ts');
    expect(policy).toContain("'FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED'");
    expect(policy).toContain('nativeFieldSourceRecord(a, id, requestedVersion)');
    const composition = readRepo('platform/composition/src/records.rs');
    expect(composition).toContain('async fn field_record_gate(');
    expect(composition).toContain('if is_native_module(module_id)');
    expect(composition).toContain('Err(native_unit_required())');
    expect(composition).toContain('require_service_workspace_record_read(&mut repository, module_id, id).await');
    // F1 successor gate: history denial, finance.read, lock-row probe.
    for (const ref of ['async fn finance_record_gate(', 'finance_purchase_denial(pool, clock, actor, module_id).await?', '"finance.accounting"', '"finance.read"', 'FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS', '"FINANCE_ACCESS_CHANGED"']) expect(composition, ref).toContain(ref);
    // One search-references call site in the native operation (r6 truth; was 3 in records.ts).
    expect(records.match(/fieldServiceSourceReadScope\(database,actor,"records"\)/g)).toHaveLength(1);
  });

  test('metric history access delegates to the relocated native report reader', () => {
    expect(exists('adapters/native-executive.ts')).toBe(false);
    expect(exists('public/native-executive.ts')).toBe(false);
    const runtime = readRepo(METRICS);
    expect(runtime).not.toContain('@erpx/field-service-server/public/native-executive');
    expect(runtime).toContain("from '@erpx/platform-native-sdk/field-service-parts'");
    expect(runtime).toContain('async function readNativeFieldReport(');
    expect(runtime).toContain('function fieldServiceMetricHistoryAccess(');
    expect(runtime).toContain("metric: 'open-service-orders'");
  });

  test('retirement:ts-statements is 0 after r3 (BEFORE=3)', () => {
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
