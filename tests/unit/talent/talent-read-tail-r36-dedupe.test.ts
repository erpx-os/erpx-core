import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const adapters = resolve(__dirname, '../../../modules/talent/server/src/adapters');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const srcRecords = (name: string) => readFileSync(resolve(__dirname, '../../../modules/records/server/src/adapters', name), 'utf8');

// The TS existence-read head is deleted: both former reads execute in the
// Rust registry successors (`talent_rd_command_receipt` bind 4,
// `talent_rd_workspace_record_read[_unpermitted]` bind 10), pinned below.
const COMMAND_RECEIPT = `SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?`;
const WORKSPACE_HEAD = `SELECT 1 FROM workspace_records WHERE module_id='talent' AND id=? AND EXISTS(`;

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('talent read-tail r36 standalone existence-read head family dedupe', () => {
  test('both former reads are retired to the native registry kinds, byte-identical heads', () => {
    const rust = src('native_talent_read_sql.rs');
    expect(rust).toContain(COMMAND_RECEIPT);
    expect(rust).toContain('sql: SQL_RD_COMMAND_RECEIPT,');
    expect(rust).toContain('bind_count: 4');
    expect(rust).toContain(WORKSPACE_HEAD);
    expect(rust).toContain('sql: SQL_RD_WORKSPACE_RECORD_READ,');
    expect(rust).toContain('sql: SQL_RD_WORKSPACE_RECORD_READ_UNPERMITTED,');
    expect(rust).toContain('(RD_WORKSPACE_RECORD_READ, 10usize)');
    expect(rust).toContain('(RD_WORKSPACE_RECORD_READ_UNPERMITTED, 10usize)');
    readOnly(COMMAND_RECEIPT);
    readOnly(WORKSPACE_HEAD);
  });

  test('TS existence head deleted, no inline existence literal remains in callers', () => {
    expect(existsSync(resolve(adapters, 'talent-read-tail-r36-sources.ts'))).toBe(false);
    const p = src('purchases.ts');
    const r = srcRecords('records.ts');
    expect(p.split('talentExistsSelect(').length - 1).toBe(0);
    expect(r.split('talentExistsSelect').length - 1).toBe(0);
    expect(p).not.toContain('"talent_rd_command_receipt",[command.key,command.operation,actor.userId,actor.companyId],database');
    expect(p).not.toContain('"SELECT 1 FROM command_receipts');
    expect(r).toContain('RECORDS_RD_TALENT_WORKSPACE_RECORD_READ');
    expect(r).toContain('RECORDS_RD_TALENT_WORKSPACE_RECORD_READ_UNPERMITTED');
    expect(r).toContain('[id, actor.companyId, actor.branchId, actor.departmentId, actor.assignmentId, actor.userId, actor.role, actor.assignmentId, actor.userId, actor.role]');
    expect(r).not.toContain('`SELECT 1 FROM workspace_records');
  });

  test('keeps native reads, binds, locks and owner-local boundary unchanged', () => {
    const p = src('purchases.ts');
    const r = srcRecords('records.ts');
    expect(p).toContain('nativeClearCommandAssertions(database, actor.companyId, key)');
    expect(r).toContain('nativeRecordsReadFirst<{ capability: string; company_id: string }>(RECORDS_RD_TALENT_WORKSPACE_RECORD_SOURCE, [id], actor.companyId, database)');
    expect(r).toContain('nativeRecordsReadFirst(permitted ? RECORDS_RD_TALENT_WORKSPACE_RECORD_READ : RECORDS_RD_TALENT_WORKSPACE_RECORD_READ_UNPERMITTED, [id, actor.companyId, actor.branchId, actor.departmentId, actor.assignmentId, actor.userId, actor.role, actor.assignmentId, actor.userId, actor.role], actor.companyId, database)');
    expect(p).toContain('"talent_rd_owner_source_locks"');
    expect(p).not.toContain('database.prepare("LOCK TABLE talent_requisitions');
    expect(p).not.toContain('nativeTalentStatement(database,"talent_rd_owner_source_locks",[])');
    expect(r).not.toContain('LOCK TABLE');
    for (const text of [p, r]) expect(text).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|pg_advisory/i);
  });

  test('lowers the talent owner SELECT KPI to 0 (r37 head deleted; r36/r27 TS heads deleted)', () => {
    const files: string[] = [];
    const walk = (d: string) => {
      for (const e of readdirSync(d, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(d, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(resolve(__dirname, '../../../modules/talent/server/src'));
    for (const re of [/SELECT/g, /\bSELECT\b/g]) {
      let count = 0;
      for (const f of files) count += (readFileSync(f, 'utf8').match(re) ?? []).length;
      expect(count).toBe(0);
      expect(count).toBeLessThan(40);
    }
  });
});
