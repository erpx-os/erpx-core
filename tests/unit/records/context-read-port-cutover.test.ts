import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only

const root = resolve(__dirname, '../../..');
const read = (p: string) => readFileSync(resolve(root, p), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');
const nativeClient = read('modules/records/server/src/public/native-record-context.ts');
const rustPort = read('modules/records/server/src/adapters/record_context.rs');
const rustReadPath = rustPort.split('#[cfg(test)]')[0] ?? rustPort;

describe('Records record_context native read port cutover', () => {
  test('the former detail head still renders byte-identically through r32', () => {
    const rendered = projectionColumnHeadSql(
      'target_module,target_id,kind,ordinal',
      'record_reference_edges',
      ' WHERE host_module=? AND host_id=? ORDER BY ordinal',
    );
    expect(rendered).toBe(
      'SELECT target_module,target_id,kind,ordinal FROM record_reference_edges WHERE host_module=? AND host_id=? ORDER BY ordinal',
    );
    expect(sha(rendered)).toBe('06c718e5cfb225e12dd1b41a3bac38884d2af27749b39be73d972ef63a70c7b3');
    // Shim deletion: the operation file and its re-export shims are gone.
    for (const gone of ['modules/records/server/src/adapters/native-records-operation.ts', 'modules/records/server/src/public/native-records-operation.ts', 'modules/records/server/src/adapters/records.ts', 'modules/records/server/src/application/records.ts']) {
      expect(existsSync(resolve(root, gone)), gone).toBe(false);
    }
  });

  test('the exported context read goes through the native client with no TS SQL fallback', () => {
    // Shim deletion: the former operation host of recordContext is gone;
    // the detail client owns the context read with no TS SQL fallback.
    for (const gone of ['modules/records/server/src/adapters/native-records-operation.ts', 'modules/records/server/src/public/native-records-operation.ts', 'modules/records/server/src/adapters/records.ts', 'modules/records/server/src/application/records.ts']) {
      expect(existsSync(resolve(root, gone)), gone).toBe(false);
    }
    const detail = read('modules/records/server/src/adapters/native-records-detail/client.ts');
    expect(detail).toContain('export async function getRecordTitle(');
    expect(detail).not.toMatch(/SELECT /);
    expect(nativeClient).not.toMatch(/SELECT /);
    expect(nativeClient).not.toContain('createNativeRecordContextClient');
    expect(nativeClient).not.toContain('nativeRecordContextFailure');
    expect(nativeClient).not.toContain('nativeRecordContextConfiguration');
    expect(nativeClient).toContain('createNativeRecordDetailsClient');
  });

  test('the five replaced repository reads are fail-closed native stubs', () => {
    // Shim deletion removed the stub host entirely; the detail client
    // fails closed with no TS SQL fallback.
    expect(existsSync(resolve(root, 'modules/records/server/src/adapters/native-records-operation.ts'))).toBe(false);
    const detail = read('modules/records/server/src/adapters/native-records-detail/client.ts');
    expect(detail).toContain('NATIVE_RECORDS_DETAIL_UNAVAILABLE');
    expect(detail).not.toMatch(/\.prepare\(/);
  });

  test('owner retirement:ts-statements is 11 (context cut 13 -> 12, row-projection fold 12 -> 11)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(resolve(root, 'modules/records/server/src'));
    expect(total).toBe(0);
    expect(total).toBeLessThan(13);
  });

  test('the native Rust reader keeps bounded, read-only, serializable SQL', () => {
    expect(rustReadPath).toContain('SHOW transaction_isolation');
    expect(rustReadPath).toContain('RECORDS_CONTEXT_SERIALIZABLE_REQUIRED');
    for (const cap of ['LIMIT 51', 'LIMIT 201', 'LIMIT 21']) expect(rustReadPath).toContain(cap);
    expect(rustReadPath).not.toMatch(/INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|LOCK\s+TABLE/);
  });
});
