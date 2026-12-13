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

// Byte oracle for the retired direct-execution guard statement (r3 contract).
const IDS = 'SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders';
const GUARD = `SELECT 1 FROM (${IDS}) native_field_record WHERE id=?`;

// Post-deletion truth (w345/w351, r6 re-pin; step-8 Set A):
// adapters/record-purchases.ts is deleted with every .ts under
// field-service/server/src. The JSON probe contract and its Rust binding
// remain. In TS, native-records-operation.ts (records.ts shim) retains
// only the search-references field scope; the TS point-read guard is
// deleted, so the guard is Rust-owned (composition field_record_gate over
// the records_rd_field_workspace_record_probe kind), pinned below.
const RECORDS = 'modules/records/server/src/adapters/native-records-operation.ts';
const RECORDS_SHIM = 'modules/records/server/src/adapters/records.ts';

describe('field_service read-tail r5 native guard cutover', () => {
  test('retired TS adapter stays deleted; no owner TS execution site remains', () => {
    expect(exists('adapters/record-purchases.ts')).toBe(false);
    expect(exists('public/record-purchases.ts')).toBe(false);
  });

  test('records successor guard fails closed for the field_service partition only', () => {
    const records = readRepo(RECORDS);
    // Step-8 Set A: no TS Field guard remains in the operation file.
    expect(records).not.toContain('function requireFieldServiceWorkspaceRecordRead(');
    expect(records).not.toContain('requireFieldServiceWorkspaceRecordRead(');
    expect(records).not.toContain('if (moduleId === "field_service")');
    expect(records).not.toContain('FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED');
    // The retired generic-image probe is no longer executed by any TS guard.
    expect(records).not.toContain('native_field_record');
    expect(records).not.toContain('probes.workspaceRecordProbe');
    // Retained row-read positives: row kinds are unchanged and the
    // actor context rides the single native row read. F1: the finance
    // history gate is Rust-owned, so no TS finance require survives.
    expect(records).not.toContain('requireFinanceWorkspaceHistory');
    for (const kind of ['records_rd_workspace_record_department', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_company']) expect(records).toContain(kind);
    expect(records).toContain("nativeRecordsReadFirst<RecordRow>(kind,[moduleId,id,...args],selection.companyId,database,undefined,actor?{userId:actor.userId,assignmentId:actor.assignmentId,");
    // Rust successors fail the native partition closed and run the
    // owner probe for every other module.
    const scope = readRepo('modules/records/server/src/adapters/field_service_record_scope.rs');
    expect(scope).toContain('pub const RD_FIELD_WORKSPACE_RECORD_PROBE: &str = "records_rd_field_workspace_record_probe";');
    expect(scope).toContain('pub const FIELD_WORKSPACE_RECORD_PROBE_SQL: &str = "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE id=?"');
    const composition = readRepo('platform/composition/src/records.rs');
    expect(composition).toContain('async fn field_record_gate(');
    expect(composition).toContain('if is_native_module(module_id)');
    expect(composition).toContain('Err(native_unit_required())');
    expect(composition).toContain('require_service_workspace_record_read(&mut repository, module_id, id).await');
    // F1 successor gate: history denial, finance.read, lock-row probe.
    for (const ref of ['async fn finance_record_gate(', 'finance_purchase_denial(pool, clock, actor, module_id).await?', '"finance.accounting"', '"finance.read"', 'FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS', '"FINANCE_ACCESS_CHANGED"']) expect(composition, ref).toContain(ref);
    const policy = readRepo('modules/records/server/src/adapters/source-record-policy.ts');
    expect(policy).toContain("'FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED'");
    expect(policy).toContain('nativeFieldSourceRecord(a, id, requestedVersion)');
  });

  test('records successor scope builder resolves the probe-backed native fragment', () => {
    const records = readRepo(RECORDS);
    expect(readRepo(RECORDS_SHIM)).toContain("export { getRecord, searchReferences } from './native-records-operation';");
    expect(records).toContain('function fieldServiceSourceReadScope(');
    expect(records).toContain("nativeRecordsFieldServiceSourceFragment('records_frag_field_service_source_records', [], actor.companyId)");
    expect(records).not.toContain(`"(workspace_records.module_id<>'field_service')"`);
    expect(records).not.toContain('NOT EXISTS(SELECT 1 FROM (SELECT id FROM field_service_agreements');
    const scope = readRepo('modules/records/server/src/adapters/field_service_record_scope.rs');
    expect(scope).toContain('FIELD_SERVICE_SOURCE_FRAGMENT_SQL');
  });

  test('the owner JSON contract and its Rust binding stay byte-identical', () => {
    expect(probes.workspaceRecordProbe).toBe(GUARD);
    expect(sha(probes.sourceReadScopeProbe)).toBe('79c64976f6e5d07073d8053d10924015cfc6f81779d936ead86b33ebcef17eea');
    expect(Object.keys(probes)).toEqual(['sourceReadScopeProbe', 'workspaceRecordProbe']);
    expect(read('adapters/record_probe.rs')).toContain('include_str!("record-probe-sources.json")');
  });

  test('retirement: no owner TS execution site, SQL literal or lock statement remains', () => {
    let selects = 0;
    let executionSites = 0;
    let locks = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          selects += (text.match(/SELECT/g) ?? []).length;
          executionSites += (text.match(/\.(?:prepare|query|execute)\(|\bassertion\(/g) ?? []).length;
          locks += (text.match(/LOCK TABLE|FOR UPDATE|FOR SHARE/gi) ?? []).length;
        }
      }
    };
    walk(srcRoot);
    expect(selects).toBe(0);
    expect(executionSites).toBe(0);
    expect(locks).toBe(0);
  });
});
