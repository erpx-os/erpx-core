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
const probeRust = read('adapters/record_probe.rs');
const probeJson = probeRust.slice(probeRust.indexOf('r##"') + 4, probeRust.indexOf('"##;'));
const probes = JSON.parse(probeJson) as {
  sourceReadScopeProbe: string;
  workspaceRecordProbe: string;
};

// Byte oracle for the retired direct-execution guard statement (r3 contract).
const IDS = 'SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders';
const GUARD = `SELECT 1 FROM (${IDS}) native_field_record WHERE id=?`;

// Post-deletion truth (w345/w351, r6 re-pin; step-8 Set A; shim deletion):
// adapters/record-purchases.ts is deleted with every .ts under
// field-service/server/src. The Rust probe const remains the owner
// contract. records.ts and native-records-operation.ts are deleted with
// their shims; the guard is Rust-owned (composition authorize_source over
// field_record_gate and the records_rd_field_workspace_record_probe kind),
// pinned below.
const RECORDS = 'modules/records/server/src/adapters/native-records-operation.ts';
const RECORDS_SHIM = 'modules/records/server/src/adapters/records.ts';

describe('field_service read-tail r5 native guard cutover', () => {
  test('retired TS adapter stays deleted; no owner TS execution site remains', () => {
    expect(exists('adapters/record-purchases.ts')).toBe(false);
    expect(exists('public/record-purchases.ts')).toBe(false);
  });

  test('records successor guard fails closed for the field_service partition only', () => {
    // Shim deletion: no TS Field guard remains because the operation
    // file itself is gone; the Rust successors below own the guard.
    expect(existsSync(resolve(repo, RECORDS))).toBe(false);
    expect(existsSync(resolve(repo, RECORDS_SHIM))).toBe(false);
    expect(existsSync(resolve(repo, 'modules/records/server/src/public/native-records-operation.ts'))).toBe(false);
    expect(existsSync(resolve(repo, 'modules/records/server/src/application/records.ts'))).toBe(false);
    // Rust successors fail the native partition closed and run the
    // owner probe for every other module.
    const scope = readRepo('modules/records/server/src/adapters/field_service_record_scope.rs');
    expect(scope).toContain('pub const RD_FIELD_WORKSPACE_RECORD_PROBE: &str = "records_rd_field_workspace_record_probe";');
    expect(scope).toContain('pub const FIELD_WORKSPACE_RECORD_PROBE_SQL: &str = "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE id=?"');
    const composition = readRepo('platform/composition/src/records.rs');
    expect(composition).toContain('fn authorize_source');
    expect(composition).toContain('fn authorize_point');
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
    // Shim deletion: the TS scope builder left with the operation file;
    // the Rust scope fragment + composition search probe own it now.
    expect(existsSync(resolve(repo, RECORDS))).toBe(false);
    expect(existsSync(resolve(repo, RECORDS_SHIM))).toBe(false);
    const scope = readRepo('modules/records/server/src/adapters/field_service_record_scope.rs');
    expect(scope).toContain('FRAG_FIELD_SERVICE_SOURCE_RECORDS');
    expect(scope).toContain('FIELD_SERVICE_SOURCE_FRAGMENT_SQL');
    const search = readRepo('platform/composition/src/records_search.rs');
    expect(search).toContain('field_record_probe(');
    expect(search).toContain('"sourceReadScopeProbe"');
    const searchRust = readRepo('modules/records/server/src/adapters/record_search.rs');
    expect(searchRust).toContain("workspace_records.module_id<>'field_service' AND NOT EXISTS({field_probe})");
    const detail = readRepo('modules/records/server/src/adapters/native-records-detail/client.ts');
    expect(detail).toContain('export async function searchReferences(');
  });

  test('the owner Rust const contract stays byte-identical', () => {
    expect(probes.workspaceRecordProbe).toBe(GUARD);
    expect(sha(probes.sourceReadScopeProbe)).toBe('79c64976f6e5d07073d8053d10924015cfc6f81779d936ead86b33ebcef17eea');
    expect(Object.keys(probes)).toEqual(['sourceReadScopeProbe', 'workspaceRecordProbe']);
    expect(read('adapters/record_probe.rs')).toContain('pub const FIELD_RECORD_PROBE_SOURCES_JSON: &str = r##"');
    expect(read('adapters/record_probe.rs')).not.toContain('include_str!("record-probe-sources.json")');
    expect(exists('adapters/record-probe-sources.json')).toBe(false);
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
