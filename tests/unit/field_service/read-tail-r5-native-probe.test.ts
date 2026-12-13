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

// Post-deletion truth (w345/w351, r6 re-pin): adapters/record-purchases.ts
// is deleted with every .ts under field-service/server/src. The JSON probe
// contract and its Rust binding remain; the records-owned successor
// guard/scope now live in native-records-operation.ts (records.ts shim)
// delegating to Rust fragment/probe kinds, pinned by successor text below.
const RECORDS = 'modules/records/server/src/adapters/native-records-operation.ts';
const RECORDS_SHIM = 'modules/records/server/src/adapters/records.ts';

describe('field_service read-tail r5 native guard cutover', () => {
  test('retired TS adapter stays deleted; no owner TS execution site remains', () => {
    expect(exists('adapters/record-purchases.ts')).toBe(false);
    expect(exists('public/record-purchases.ts')).toBe(false);
  });

  test('records successor guard fails closed for the field_service partition only', () => {
    const records = readRepo(RECORDS);
    expect(records).toContain('function requireFieldServiceWorkspaceRecordRead(');
    expect(records).toContain('if (moduleId === "field_service")');
    expect(records).toContain('FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED');
    // The retired generic-image probe is no longer executed by any TS guard.
    expect(records).not.toContain('native_field_record');
    expect(records).not.toContain('probes.workspaceRecordProbe');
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
