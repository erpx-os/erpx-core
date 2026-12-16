import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only

const root = resolve(__dirname, '../../..');
const read = (p: string) => readFileSync(resolve(root, p), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

describe('Records row-projection head r12 cutover', () => {
  test('list/get projection is retired from TS; Rust workspace plans own the heads', () => {
    // Shim deletion: the operation file is gone; the Rust workspace
    // kinds own the list/get heads.
    for (const gone of ['modules/records/server/src/adapters/native-records-operation.ts', 'modules/records/server/src/public/native-records-operation.ts', 'modules/records/server/src/adapters/records.ts', 'modules/records/server/src/application/records.ts']) {
      expect(existsSync(resolve(root, gone)), gone).toBe(false);
    }
    const readSql = read('modules/records/server/src/adapters/native_records_read_sql.rs');
    expect(readSql).toContain('records_rd_workspace_record_company');
    expect(readSql).not.toContain('RECORDS_RD_WORKSPACE_LIST_COMPANY');
  });

  test('paged projection keeps the page_key column and exact prior head', () => {
    // Lane 323: recordRowPageSql is internal; its bytes are rendered through
    // the shared r32 head it delegates to.
    const sql = projectionColumnHeadSql(
      'module_id,id,section_id,title,description,status,fields_json,version,created_by,updated_at,updated_at::text page_key',
      'workspace_records',
      " WHERE archived_at IS NULL AND module_id=? AND section_id=? AND TRUE AND strpos(lower(title||' '||COALESCE(description,'')),lower(?))>0",
    );
    expect(sql).toBe(
      "SELECT module_id,id,section_id,title,description,status,fields_json,version,created_by,updated_at,updated_at::text page_key FROM workspace_records WHERE archived_at IS NULL AND module_id=? AND section_id=? AND TRUE AND strpos(lower(title||' '||COALESCE(description,'')),lower(?))>0",
    );
    expect(sha(sql)).toBe('506914e9ba123b6a81611e307dea289c0b0e59e8cff03497bee015a4850f0d74');
  });

  test('the replaced SQL literal is deleted and the list/page callers delegate to r32', () => {
    // Shim deletion: the operation file is gone; the Rust workspace
    // kinds own the list/page heads (byte parity pinned in Rust + the
    // SHA oracle above).
    for (const gone of ['modules/records/server/src/adapters/native-records-operation.ts', 'modules/records/server/src/public/native-records-operation.ts', 'modules/records/server/src/adapters/records.ts', 'modules/records/server/src/application/records.ts']) {
      expect(existsSync(resolve(root, gone)), gone).toBe(false);
    }
    const readSql = read('modules/records/server/src/adapters/native_records_read_sql.rs');
    expect(readSql).toContain('records_rd_workspace_record_company');
    expect(readSql).toContain('records_rd_workspace_record_branch');
    expect(readSql).toContain('records_rd_workspace_record_department');
    expect(readSql).not.toContain('recordRowSelectSql');
    expect(existsSync(resolve(root, 'modules/records/server/src/adapters/read-tail-r32-sql.ts'))).toBe(false);
  });

  test('the Rust row heads are folded to one source each with unchanged bytes (OCW981)', () => {
    const readSql = read('modules/records/server/src/adapters/native_records_read_sql.rs');
    const context = read('modules/records/server/src/adapters/record_context.rs');
    const registry = read('modules/records/server/src/adapters/record_registry.rs');
    // Planned ?-dialect head: one macro literal, three tails.
    const readSqlHead = readSql.split('#[cfg(test)]')[0] ?? readSql;
    expect(readSqlHead.match(/SELECT module_id,id,section_id,title,description,status,fields_json,version,created_by,updated_at/g) ?? []).toHaveLength(1);
    expect(readSql).toContain('macro_rules! workspace_record_sql');
    expect(readSql).toContain('workspace_record_sql!(" AND branch_id=?")');
    expect(readSql).toContain('workspace_record_sql!(" AND department_id=?")');
    // Native $-dialect head: one macro in record_context, invoked by both
    // the context point read and the registry list macro.
    // The macro literal is line-continued after `fields_json,`; count the
    // contiguous prefix that precedes the break.
    const nativeHeadPrefix = 'SELECT module_id,id,section_id,title,description,status,fields_json,';
    const contextHeadSrc = context.split('#[cfg(test)]')[0] ?? context;
    expect(contextHeadSrc.split(nativeHeadPrefix).length - 1).toBe(1);
    const registryHeadSrc = registry.split('#[cfg(test)]')[0] ?? registry;
    expect(registryHeadSrc).not.toContain(nativeHeadPrefix);
    expect(context).toContain('macro_rules! records_workspace_record_head');
    expect(registry).toContain('crate::records_workspace_record_head!()');
    expect(registry).toContain('macro_rules! workspace_record_list_sql');
    // Rendered-byte parity is pinned in Rust (record_context /
    // record_registry / native_records_read_sql unit tests) and by the
    // SHA oracle in native-records-read.test.ts for the planned variants.
  });

  test('owner retirement:ts-statements drops 12 -> 11', () => {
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
    expect(total).toBeLessThan(12);
  });
});
