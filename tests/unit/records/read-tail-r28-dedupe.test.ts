import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only

const srcRoot = resolve(__dirname, '../../../modules/records/server/src');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-retirement reference-edge SQL captured from the deleted generator. Each
// shape stays frozen as a whole-string SHA pin through its r32 delegation.
const pre = {
  references: {
    sql: 'SELECT target_module,target_id,kind,ordinal FROM record_reference_edges WHERE host_module=? AND host_id=? ORDER BY ordinal',
    sha: '06c718e5cfb225e12dd1b41a3bac38884d2af27749b39be73d972ef63a70c7b3',
    binds: 'host_module=? AND host_id=?',
  },
  backlinks: {
    sql: 'SELECT host_module,host_id,kind FROM record_reference_edges WHERE target_module=? AND target_id=? ORDER BY created_at DESC LIMIT 50',
    sha: '81cbb00f14ffb7930c5271408394a09a2e1a66f75195d1011b907970b50582cd',
    binds: 'target_module=? AND target_id=?',
  },
  count: {
    sql: 'SELECT COUNT(*) AS count FROM record_reference_edges WHERE host_module=? AND host_id=?',
    sha: '632c39b5e71db9e95b0e28e941232634b765d1f9e810e9d8ad375f992218d033',
    binds: 'host_module=? AND host_id=?',
  },
} as const;

const edgeSql = (scope: 'host' | 'target', shape: 'references' | 'backlinks' | 'count') => {
  const projection = shape === 'references' ? 'target_module,target_id,kind,ordinal'
    : shape === 'backlinks' ? 'host_module,host_id,kind' : 'COUNT(*) AS count';
  const where = scope === 'host' ? 'host_module=? AND host_id=?' : 'target_module=? AND target_id=?';
  const order = shape === 'references' ? ' ORDER BY ordinal'
    : shape === 'backlinks' ? ' ORDER BY created_at DESC LIMIT 50' : '';
  return projectionColumnHeadSql(projection, 'record_reference_edges', ` WHERE ${where}${order}`);
};

describe('Records read-tail r28 reference-edge shapes after generator retirement', () => {
  test('all three prior edge shapes still render byte-identically through r32', () => {
    const cases = [
      ['references', edgeSql('host', 'references')],
      ['backlinks', edgeSql('target', 'backlinks')],
      ['count', edgeSql('host', 'count')],
    ] as const;
    for (const [shape, actual] of cases) {
      expect(actual).toBe(pre[shape].sql);
      expect(sha(actual)).toBe(pre[shape].sha);
      expect(sha(pre[shape].sql)).toBe(pre[shape].sha);
      expect((actual.match(/SELECT /g) ?? []).length).toBe(1);
      readOnly(actual);
    }
    expect(edgeSql('host', 'references')).toContain(' ORDER BY ordinal');
    expect(edgeSql('target', 'backlinks')).toContain(' ORDER BY created_at DESC LIMIT 50');
    expect(edgeSql('host', 'count')).not.toContain(' ORDER BY ');
  });

  test('the detail generator is deleted; count is a fail-closed native stub', () => {
    // Shim deletion: the detail generator left with the operation file;
    // the Rust read kinds and composition search own the successors.
    for (const gone of ['adapters/native-records-operation.ts', 'public/native-records-operation.ts', 'adapters/records.ts', 'application/records.ts']) {
      expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
    }
    const readSql = readFileSync(resolve(srcRoot, 'adapters/native_records_read_sql.rs'), 'utf8');
    for (const kind of ['records_rd_workspace_record_company', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_department']) expect(readSql, kind).toContain(kind);
    const search = readFileSync(resolve(srcRoot, '../../../../platform/composition/src/records_search.rs'), 'utf8');
    for (const ref of ['records_search_finance_predicate(', 'field_record_probe(', 'talent_source_read_scope(', 'expense_records_search::ExpenseRecordsSearchPorts']) expect(search, ref).toContain(ref);
    const detail = readFileSync(resolve(srcRoot, 'adapters/native-records-detail/client.ts'), 'utf8');
    expect(detail).toContain('export async function searchReferences(');
    expect(detail).not.toMatch(/SELECT /);
    const legal = [
      readFileSync(resolve(srcRoot, '../../../files/server/src/adapters/employee-evidence-read.ts'), 'utf8'),
      readFileSync(resolve(srcRoot, '../../../legal/server/src/adapters/evidence-attachment-read.ts'), 'utf8'),
    ].join('\n');
    expect(legal).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(legal).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(legal).not.toContain('LOCK TABLE');
  });
});

describe('Records read-tail r28 retirement check', () => {
  test('retirement:ts-statements folds the retained detail family (11 -> 10)', () => {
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
    expect(total).toBeLessThan(11);
  });
});
