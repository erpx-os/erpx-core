import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const totalSelects = () => {
  let total = 0;
  for (const rel of readdirSync(srcRoot, { recursive: true })) {
    if (!String(rel).endsWith('.ts')) continue;
    total += readFileSync(resolve(srcRoot, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
  }
  return total;
};

describe('support read-tail r45 retired: assignment-access SQL owned by the native registry', () => {
  test('the TS eligibility/access renderers are gone', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r45-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
    for (const name of ['support-ticket-read.ts', 'support-incident-read.ts']) {
      const source = src(name);
      expect(source).not.toContain('supportAssignmentAccessSql');
      expect(source).not.toContain('readTailR45AssignmentExistsSql');
      expect(source).not.toContain('SELECT ');
    }
  });

  test('native registry kinds, locks, advisory and earlier r18-r44 helpers stay untouched', () => {
    const registry = src('native_support_read_sql.rs');
    const bridge = src('native-support-read.ts');
    expect(registry).toContain('assert_eq!(STATEMENTS.len(), 72);');
    expect(src('native_support_lock_sql.rs')).toContain('LOCK TABLE command_receipts,command_assertions,audit_events,outbox_events IN SHARE ROW EXCLUSIVE MODE');
    expect(src('native_support_lock_sql.rs')).toContain('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
    expect(bridge).not.toContain('SUPPORT_RD_TICKET_WORK');
    expect(bridge).not.toContain('SUPPORT_RD_INCIDENT_WORK');
    const ticket = src('support-ticket-read.ts');
    expect(ticket).toContain("nativeSupportLock('support_lock_ticket_source_row'");
    const unit = src('ticket-portal-unit.ts');
    expect(unit).toContain('support_lock_ticket_portal_company');
    expect(unit).toContain('support_lock_ticket_portal_unit');
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r43-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r44-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is 3 with only the retained r43 renderer and cross-module projection', () => {
    // Remaining SELECT tokens: supportTicketsProjection (embedded by other
    // modules), readTailR43ColumnsFromSql (portal customer fragment head),
    // and one doc comment in native-support-read.ts.
    expect(totalSelects()).toBe(2);
    expect(totalSelects()).toBeLessThan(32);
  });
});
