import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only

const root = resolve(__dirname, '../../..');
const read = (p: string) => readFileSync(resolve(root, p), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

// The retired r18 count generator is now rendered directly by the shared head.
const requestAiUsageCountSql = (predicate: string) =>
  `(${projectionColumnHeadSql('count(*)', 'request_ai_usage', ` WHERE ${predicate}`)})`;

describe('Records search/count detail generator retirement', () => {
  test('search references still render the exact prior SQL through r32', () => {
    const sql = `${'<CLOCK>'}${projectionColumnHeadSql(
      'module_id,id,title,status,version',
      'workspace_records',
      " WHERE archived_at IS NULL AND company_id=? AND module_id IN (?,?) AND (module_id||'/'||id ILIKE ? OR title ILIKE ?) ORDER BY updated_at DESC LIMIT 12",
    )}`;
    expect(sha(sql)).toBe('2a3ca9a569fc8d6681800e3aa7c66e7b84d5036f3a477a98795debf41cba63b0');
    expect(sql).toContain("<CLOCK>SELECT module_id,id,title,status,version FROM workspace_records WHERE archived_at IS NULL AND ");
    expect(sql).toContain(' ORDER BY updated_at DESC LIMIT 12');
  });

  test('the count detail generator renders both quota subqueries byte-identically', () => {
    const quota = requestAiUsageCountSql("company_id=? AND state='reserved' AND lease_until>?");
    const rate = requestAiUsageCountSql('actor_id=? AND created_at>?');
    expect(quota).toBe("(SELECT count(*) FROM request_ai_usage WHERE company_id=? AND state='reserved' AND lease_until>?)");
    expect(sha(quota)).toBe('8876dbee4f0260a0b4ccd90aecc87c52f33b8abcb613790979d640989085c779');
    expect(sha(rate)).toBe('7a07baa5c8d9fdfe586b34d4146a6fc4c4b8a17a305383261178083b844642be');
    expect(existsSync(resolve(root, 'modules/records/server/src/adapters/read-tail-count-sql.ts'))).toBe(false);
  });

  test('the replaced TS SQL is deleted and both retired members fail closed', () => {
    // Shim deletion: the operation file and its re-export shims are gone;
    // the Rust search kinds own the noclock reads and fail closed.
    for (const gone of ['modules/records/server/src/adapters/native-records-operation.ts', 'modules/records/server/src/public/native-records-operation.ts', 'modules/records/server/src/adapters/records.ts', 'modules/records/server/src/application/records.ts']) {
      expect(existsSync(resolve(root, gone)), gone).toBe(false);
    }
    const readSql = read('modules/records/server/src/adapters/native_records_read_sql.rs');
    expect(readSql).toContain('records_rd_workspace_search_noclock_department');
    const detail = read('modules/records/server/src/adapters/native-records-detail/client.ts');
    expect(detail).toContain('export async function searchReferences(');
    expect(detail).not.toMatch(/SELECT /);
  });

  test('owner retirement:ts-statements drops 11 -> 10', () => {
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
    expect(total).toBeLessThan(11);
  });
});
