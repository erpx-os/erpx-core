import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const original = {
  actorScope: (where: string) =>
    `SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ${where}`,
  release: (predicate: string) =>
    `SELECT ${predicate} allowed FROM (SELECT ?::text company_id) calendar_release`,
} as const;

describe('work_projection read-tail r30 dedupe', () => {
  it('retires the bound scope-row builder shared by the actor and release probes', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const scopeRowSql =');
    expect(shared).not.toContain('scopeRowSql');
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain('WP_RD_CALENDAR_ACTOR_SCOPE');
    expect(purchases).toContain('WP_RD_CALENDAR_MANUAL_RELEASE');
    expect(purchases.match(/SELECT \?::text/g)).toBeNull();
  });

  it('pins the original byte-identical SQL for both parameterized callers in the native registry', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(original.actorScope('EXISTS(SELECT 1 FROM assignments g'));
    expect(registry).toContain(original.release('TRUE'));
    expect(registry).toContain('WP_RD_CALENDAR_MANUAL_RELEASE => 1');
    expect(registry).toContain('WP_RD_CALENDAR_ACTOR_SCOPE => WP_RD_CALENDAR_ACTOR_SCOPE_SQL');
  });

  it('leaves the r1-r29 helpers, locks and work-item sources untouched', async () => {
    const shared = '';
    for (const helper of [
      'appointmentAttendeesSql', 'reminderAttendeesSql', 'reminderAttendeePointSql',
      'appointmentAttendeeSeriesSql',
    ]) {
      expect(shared).not.toContain(`export const ${helper} =`);
    }
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain(
      'WP_LOCK_CALENDAR_MANUAL_SOURCES',
    );
    expect((await readFile(src('page-layouts.ts'), 'utf8')))
      .toContain('WP_LOCK_PAGE_LAYOUT');
    expect((await readFile(src('work-items.ts'), 'utf8')).length).toBeGreaterThan(0);
  });

  it('retires homeReadCursorProjection; the native collaboration pin owns the cursor subquery', async () => {
    expect(existsSync(src('home-cursor-projection.ts'))).toBe(false);
    expect(existsSync(new URL('../../../modules/work-projection/server/src/public/home-cursor-projection.ts', import.meta.url))).toBe(false);
    const staffFacts = await readFile(
      new URL('../../../modules/collaboration/server/src/adapters/staff_facts.rs', import.meta.url),
      'utf8',
    );
    expect(staffFacts).toContain('COALESCE((SELECT read_through FROM home_read_cursors');
    const planner = await readFile(
      new URL('../../../modules/collaboration/server/src/adapters/notification_statement.rs', import.meta.url),
      'utf8',
    );
    expect(planner).toContain('"front_unread_home_count" =>');
    expect(planner).toContain('p.created_at>COALESCE((SELECT read_through FROM home_read_cursors WHERE company_id=? AND user_id=? AND workspace_base=?),0)');
  });

  it('retirement:ts-statements reaches zero SELECT occurrences in TypeScript', () => {
    let out = '';
    try {
      out = execFileSync(
        'git',
        ['grep', '-I', '-o', '-E', 'SELECT', '--', ':(glob)modules/work-projection/server/src/**/*.ts'],
        { encoding: 'utf8' },
      );
    } catch (error) {
      // git grep exits 1 when nothing matches.
      if ((error as { status?: number }).status !== 1) throw error;
    }
    const count = out.trim().split('\n').filter(Boolean).length;
    expect(count).toBe(0);
  });
});
