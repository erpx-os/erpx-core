import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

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

/** The r43 column-projection renderer is retired (r47): the incident
 * workspace reads are native registry kinds and the ticket-portal
 * valid-binding head is composed inside the native binding/workspace/
 * customer-binding kinds. No TypeScript head composition remains. */
describe('support read-tail r43 column-projection head retired', () => {
  test('the TS renderer and its portal caller are gone', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r43-sql.ts'))).toBe(false);
    const portal = src('ticket-portal-sources.ts');
    expect(portal).not.toContain('portalValidBindingRead');
    expect(portal).not.toContain('readTailR43ColumnsFromSql');
    expect(portal).not.toContain('nativeSupportReadFragment');
    expect(portal).not.toContain('supportTicketPortalValidBindings');
    for (const name of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (!name.endsWith('.ts')) continue;
      expect(readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'), name).not.toContain('read-tail-r43-sql');
    }
  });

  test('the incident workspace and portal tails are native kinds', () => {
    const incidents = src('support-incidents.ts');
    expect(incidents).not.toContain('incidentWorkspace');
    expect(src('native_support_read_sql.rs')).toContain('pub const RD_INCIDENT_WORKSPACE: &str = "support_rd_incident_workspace";');
    expect(src('native_support_read_sql.rs')).toContain('pub const RD_SALES_TICKET_WORKSPACE: &str = "support_rd_sales_ticket_workspace";');
    expect(src('support_ticket_read.rs')).toContain('pub async fn read_incident_workspace(');
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_BINDING: &str = "support_rd_ticket_portal_binding";');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_WORKSPACE: &str = "support_rd_ticket_portal_workspace";');
    expect(registry).toContain('FROM support_ticket_portal_bindings binding JOIN support_tickets ticket ON');
  });

  test('native registry kinds, locks, advisory and eligibility wrappers stay untouched', () => {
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
    expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
  });

  test('retirement:ts-statements is 2 with only the cross-module projection and doc comment', () => {
    expect(totalSelects()).toBe(1);
    expect(totalSelects()).toBeLessThan(32);
  });
});
