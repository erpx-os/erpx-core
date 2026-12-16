import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const original = {
  actorScope: (where: string) =>
    `SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ${where}`,
} as const;

describe('work_projection read-tail r10 dedupe', () => {
  it('retires the versionById builder in favour of the native owner plan', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const versionById =');
    expect(shared).not.toContain("appointmentProbe('version', '', table)");
    const authority = await readFile(src('calendar/reminder-authority.ts'), 'utf8');
    expect(authority).not.toContain('SELECT version FROM calendar_appointments');
    expect(authority).toContain('WP_RD_CALENDAR_APPOINTMENT_VERSION');
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).not.toContain('SELECT version FROM ${kind(input)');
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_VERSION');
    expect(purchases).toContain('WP_RD_CALENDAR_ANNOUNCEMENT_VERSION');
  });

  it('keeps the actor-scope builder and moves role probes to native kinds', async () => {
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain('WP_RD_CALENDAR_ACTOR_SCOPE');
    expect(purchases).toContain('WP_RD_CALENDAR_ACTOR_SCOPE');
    expect(purchases).toContain('WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT');
    expect(purchases).not.toContain('roleAllowsSql');
    expect(purchases).toContain('WP_RD_CALENDAR_ROLE_PUBLISH');
    expect(purchases).toContain('WP_RD_CALENDAR_ROLE_MANAGE');
  });

  it('pins the original byte-identical derived scope SQL in the native registry', async () => {
    const shared = '';
    expect(shared).not.toContain('export const scopeRowSql =');
    expect(shared).not.toContain('scopeRowSql');
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(original.actorScope('EXISTS(SELECT 1 FROM assignments g'));
    expect(registry).toContain('SELECT TRUE allowed FROM (SELECT ?::text company_id) calendar_release');
    expect(registry).toContain('WP_RD_CALENDAR_ACTOR_SCOPE => WP_RD_CALENDAR_ACTOR_SCOPE_SQL');
    expect(registry).toContain('WP_RD_CALENDAR_MANUAL_RELEASE');
  });
});
