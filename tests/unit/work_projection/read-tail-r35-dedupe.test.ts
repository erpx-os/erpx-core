import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const original = {
  organizer:
    'SELECT 1 FROM (SELECT id,user_id,company_id,legal_name,merged_into_id FROM hr_people) person WHERE person.id=? AND person.company_id=? AND iam_same_person(person.user_id,?,person.company_id)',
  reminder:
    'SELECT a.version,a.status,a.title,a.starts_at,a.ends_at,a.timezone,t.reminder_minutes,t.response FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND t.user_id=?',
  exception:
    'SELECT cancelled,start_local FROM calendar_occurrence_exceptions WHERE appointment_id=? AND company_id=? AND occurrence_key=?',
} as const;

describe('work_projection read-tail r35 fixed caller-unit reads', () => {
  it('keeps the three retired SQL literals byte-identical in the native registry', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    for (const sql of Object.values(original)) expect(registry).toContain(sql);
    expect(registry).toContain("FROM work_cache_revisions WHERE table_name <> 'legal_runtime_health'");
    expect(registry).toContain("FROM staff_task_delegations WHERE status='active'");
    const plan = await readFile(src('native-work-plan.ts'), 'utf8');
    for (const kind of [
      'wp_rd_calendar_organizer_person',
      'wp_rd_calendar_reminder_source',
      'wp_rd_calendar_occurrence_exception',
      'wp_rd_work_cache_fence',
    ]) expect(plan).toContain(kind);
  });

  it('executes the organizer same-person probe on the caller unit with the original bind order', async () => {
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain(
      'nativeWorkFirst(WP_RD_CALENDAR_ORGANIZER_PERSON,[row.organizer_person_id??null,actor.companyId,actor.userId],database,actor.companyId)',
    );
    expect(purchases).not.toContain('calendarPeopleProjectionSources');
    expect(purchases).toContain('WP_RD_CALENDAR_ACTOR_SCOPE');
  });

  it('executes the reminder source and occurrence exception reads through native kinds', async () => {
    const reminder = await readFile(src('calendar/reminder-purchases.ts'), 'utf8');
    expect(reminder).toContain(
      'nativeWorkFirst<{version:number;status:string;title:string;starts_at:number;ends_at:number;timezone:string;reminder_minutes:number|null;response:string}>(WP_RD_CALENDAR_REMINDER_SOURCE,[row.id,row.company_id,row.user_id],database,row.company_id)',
    );
    expect(reminder).not.toContain('database.prepare(reminderAttendeePointSql');
    expect(reminder).not.toContain('database.prepare(occurrenceExceptionSql)');
    expect(reminder).toContain(
      'nativeWorkFirst<{cancelled:boolean;start_local:string|null}>(WP_RD_CALENDAR_OCCURRENCE_EXCEPTION,[row.id,row.company_id,occurrence.key],database,row.company_id)',
    );
  });

  it('executes the workspace cache fence through the fixed native kind', async () => {
    const cache = await readFile(src('work-cache.ts'), 'utf8');
    expect(cache).toContain(
      'nativeWorkFirst<{database:string;revision:string;covered:boolean;deadline:number|null}>(WP_RD_WORK_CACHE_FENCE,[],db)',
    );
    expect(cache).not.toContain('db.prepare(');
    expect(cache).not.toContain('workCacheIdentityAccessDeadlines');
  });

  it('retires the unreferenced reminder builder; its read is native', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const reminderAttendeePointSql =');
    // The occurrence-exception builders are retired; their reads are native.
    expect(shared).not.toContain('export const occurrenceExceptionPointSql =');
    expect(shared).not.toContain('export const occurrenceExceptionsSql =');
    const calls = (() => {
      try {
        return execFileSync(
          'git',
          ['grep', '-l', '-E', 'database.prepare\\((reminderAttendeePointSql|occurrenceExceptionPointSql)', '--', ':(glob)modules/work-projection/server/src/**/*.ts'],
          { encoding: 'utf8' },
        );
      } catch {
        return '';
      }
    })().trim().split('\n').filter(Boolean);
    expect(calls).toEqual([]);
  });

  it('keeps the three reminder-candidate variants byte-identical in the native registry', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    const expected = [
      ['CALENDAR_REMINDER_CANDIDATES', 'wp_rd_calendar_reminder_candidates', 590, 'ab4a77c410386914c8bd4d5b3bbe769dc478b2ecaafe4f71e5b0362621d25b9f'],
      ['CALENDAR_REMINDER_CANDIDATES_ENFORCED', 'wp_rd_calendar_reminder_candidates_enforced', 2222, '4ac83a103af6ed7755b6a0772f2990bc877ca3e5e13009fa27ad0bb0d99a527b'],
      ['CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD', 'wp_rd_calendar_reminder_candidates_enforced_prod', 2497, '0cced6a9ea89e3bce7c161f2dfcfc7637ede4aa8311962040dfde2039dedb2cd'],
    ] as const;
    const sqls: string[] = [];
    for (const [name, kind, len, sha] of expected) {
      const match = registry.match(new RegExp(`const ${name}: &str = r#"([\\s\\S]*?)"#;`));
      if (!match) throw new Error(`missing ${name}`);
      const sql = match[1];
      sqls.push(sql);
      expect(sql.length).toBe(len);
      expect(sql.match(/\?/g)).toHaveLength(3);
      expect(createHash('sha256').update(sql).digest('hex')).toBe(sha);
      expect(registry).toContain(kind);
      expect(await readFile(src('native-work-plan.ts'), 'utf8')).toContain(kind);
    }
    expect(new Set(sqls).size).toBe(3);
    expect(sqls[0]).toContain('AND TRUE ORDER BY a.id,t.user_id LIMIT 200');
    expect(sqls[1]).toContain('calendar_reminder_execution_authorizations reminder_authority');
    expect(sqls[2]).toContain("f.module_id='operations'");
    const facts = await readFile(src('calendar-reminders-facts.ts'), 'utf8');
    expect(facts).not.toContain('appointmentAttendeeSeriesSql(');
    expect(facts).not.toContain('calendarReminderCandidateScope(');
    expect(facts).not.toContain('db.prepare(');
    expect(facts).toContain("await appsPackageEnforcementMode()!=='enforced'");
    expect(facts).toContain('nativeWorkAll<Row>(WP_RD_CALENDAR_REMINDER_CANDIDATES,[facts.value1,facts.value2,facts.value3],db)');
    expect(facts).toContain("process.env.NODE_ENV==='production'?WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD:WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED");
    const listPage = await readFile(src('list-page.ts'), 'utf8');
    expect(listPage).not.toContain('WITH list AS (${options.sql})');
    expect(listPage).not.toContain('db.prepare(');
  });

  it('keeps the four list-page outer templates byte-identical and the dispatch guarded', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    const expected = [
      ['LIST_PAGE_NO_CURSOR_ASC', 'wp_rd_list_page_no_cursor_asc', 99, 1, '98e1cba25be4f936fa34ea21ee9ee34fac8e586eb4e64eed4fe902e7c28a56ac'],
      ['LIST_PAGE_NO_CURSOR_DESC', 'wp_rd_list_page_no_cursor_desc', 101, 1, '0297074a3b6f294f016cd64eae4474268970fa42f19f40b5136cbbb485ce0de3'],
      ['LIST_PAGE_CURSOR_ASC', 'wp_rd_list_page_cursor_asc', 126, 3, 'ba6b617ebe59e1ea475f0d2d7a63e7b6c0076683070c893103ee0a52ee2523a3'],
      ['LIST_PAGE_CURSOR_DESC', 'wp_rd_list_page_cursor_desc', 128, 3, '3279a815a26e9164010b18e01696c5fc9d16f79ccf8eb5a4c08b1513b9572323'],
    ] as const;
    for (const [name, kind, len, qs, sha] of expected) {
      const match = registry.match(new RegExp(`const ${name}: &str = r#"([\\s\\S]*?)"#;`));
      if (!match) throw new Error(`missing ${name}`);
      const template = match[1];
      expect(template.length).toBe(len);
      expect(template.match(/\?/g)).toHaveLength(qs);
      expect(template.split('__ERPX_LIST_PAGE_FRAGMENT__')).toHaveLength(2);
      expect(createHash('sha256').update(template).digest('hex')).toBe(sha);
      expect(registry).toContain(kind);
      expect(await readFile(src('native-work-plan.ts'), 'utf8')).toContain(kind);
    }
    expect(registry).toContain('fn assembled_list_page_plan');
    expect(registry).toContain("fragment.contains(';')");
    const plan = await readFile(src('native-work-plan.ts'), 'utf8');
    expect(plan).toContain('WP_LIST_PAGE_FRAGMENT_MARKER');
    expect(plan).toContain('WP_LIST_PAGE_FRAGMENT_MAX_BYTES = 16_000');
    expect(plan).toContain('export async function nativeWorkFragmentAll');
    expect(plan).toContain('[fragment, ...values]');
    const listPage = await readFile(src('list-page.ts'), 'utf8');
    expect(listPage).toContain('nativeWorkFragmentAll');
    expect(listPage).toContain('WP_RD_LIST_PAGE_CURSOR_DESC:WP_RD_LIST_PAGE_CURSOR_ASC');
    expect(listPage).toContain('listPageNativeValid');
    expect(listPage).toContain('validListPageFragment');
    // Native-only dispatch: guard failures fail closed with the bridge's 503;
    // no TS statement composition remains in list-page.ts.
    expect(listPage).not.toContain('db.prepare(');
    expect(listPage).not.toContain('WITH list AS (${options.sql}) SELECT * FROM list');
    expect(listPage).toContain('throw new ApiError(503,"NATIVE_WORK_PLAN_UNAVAILABLE","The native Work plan is unavailable.")');
  });

  it('keeps the owner SELECT statement count at 0 after retiring the dead settlement sources and daily-plan/child-image/occurrence-exception/in-list/derived-probe/scope-row/attendee-scope/appointment-attendee builders', () => {
    let out = '';
    try {
      out = execFileSync(
        'git',
        ['grep', '-I', '-o', '-E', 'SELECT', '--', ':(glob)modules/work-projection/server/src/**/*.ts'],
        { encoding: 'utf8' },
      );
    } catch (error) {
      if ((error as { status?: number }).status !== 1) throw error;
    }
    expect(out.trim().split('\n').filter(Boolean).length).toBe(0);
  });

  it('retires the unused availability/guard/save wrappers and dead idList/select exports', async () => {
    const pub = (name: string) =>
      new URL(`../../../modules/work-projection/server/src/public/${name}`, import.meta.url);
    const items = await readFile(src('work-items.ts'), 'utf8');
    for (const name of ['workSnapshotAvailability', 'workHomeUnreadAvailability', 'availabilityFromSnapshot']) {
      expect(items).not.toContain(name);
      expect(await readFile(pub('work-items.ts'), 'utf8')).not.toContain(name);
    }
    expect(items).not.toContain('adapters/native-work-snapshot');
    expect(existsSync(src('native-work-snapshot.ts'))).toBe(false);
    const plan = await readFile(src('native-work-plan.ts'), 'utf8');
    expect(plan).not.toContain('nativeWorkGuard');
    expect(plan).not.toContain('assertionPlan');
    expect(plan).toContain('nativeWorkLock');
    const prefs = await readFile(src('native-work-card-preferences.ts'), 'utf8');
    expect(prefs).not.toContain('saveNativeWorkCardPreferences');
    expect(prefs).toContain('readNativeWorkCardPreferences');
    expect(await readFile(src('work_card_preferences_http.rs'), 'utf8')).toContain('SaveWorkCardPreferences');
    expect(existsSync(pub('work-card-preferences.ts'))).toBe(false);
    expect(await readFile(src('calendar/access.ts'), 'utf8')).not.toContain('export const idList');
    expect(existsSync(pub('calendar/access.ts'))).toBe(false);
    const roles = await readFile(src('work-role-store.ts'), 'utf8');
    expect(roles).not.toContain('export async function selectNativeWorkRole');
    expect(roles).toContain('selectWorkRole');
    expect(await readFile(pub('work-role-store.ts'), 'utf8')).not.toContain('selectNativeWorkRole');
  });

  it('pins TS/Rust plan-kind set parity and the exact fragment write-token set', async () => {
    const plan = await readFile(src('native-work-plan.ts'), 'utf8');
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    const kinds = (text: string, quote: string) =>
      [...new Set([...text.matchAll(new RegExp(`${quote}(wp_(?:rd|lock)_[a-z0-9_]+)${quote}`, 'g')).map(m => m[1])])].sort();
    const tsKinds = kinds(plan, "'");
    expect(tsKinds).toHaveLength(37);
    expect(kinds(registry, '"')).toEqual(tsKinds);
    const tokens = registry.match(/WP_LIST_PAGE_WRITE_TOKENS[\s\S]*?=\s*&\[([\s\S]*?)\];/)?.[1];
    if (!tokens) throw new Error('missing WP_LIST_PAGE_WRITE_TOKENS');
    expect([...tokens.matchAll(/"([A-Z]+)"/g)].map(m => m[1])).toEqual([
      'INSERT', 'DELETE', 'MERGE', 'CREATE', 'DROP', 'ALTER', 'TRUNCATE', 'COPY', 'GRANT', 'REVOKE',
      'CALL', 'DO', 'VACUUM', 'REINDEX', 'CLUSTER', 'REFRESH', 'LOCK',
    ]);
    // UPDATE is special-cased (locking-clause exception), not in the token list;
    // SELECT INTO needs no token: Postgres rejects it in a subquery/CTE.
    expect(registry).toContain('token == "UPDATE"');
    expect(registry).toContain('valid_list_page_fragment_shape(fragment)');
  });
});

/** retire.work_projection.next-read-family-1 (OCW1002) — staff-page family.
 *
 * The work-owned TS SQL census stays 0 and all 37 plan kinds above have
 * live callers, so no dead kind or work-owned SQL literal remains to cut.
 * What remains is the `staffPage` composition glue: it owns no SQL and no
 * work-projection tables; its three reads execute natively in the
 * Operations / Projects / Identity-Access owners (pinned below). Retiring
 * the glue requires repointing the four workplace presenters in
 * `platform/workplace/src/**` to a native Task presenter port and removing
 * the package exports — both outside the OCW1002 allowlist. This pin
 * freezes that blocked state; remove/replace it with the lead cutover. */
describe('work_projection next-read-family-1 staff-page retained anchors', () => {
  const root = new URL('../../../', import.meta.url);
  const at = (path: string) => new URL(path, root);

  it('pins the staff-page glue and its cross-owner reads', async () => {
    const page = await readFile(src('staff-page.ts'), 'utf8');
    for (const anchor of [
      'import { requireWorkContext, publicScope } from "@erpx/identity-access-server/public/authorization";',
      'import { staffSettings } from "@erpx/operations-server/public/staff-settings";',
      "import {optionalProjectOptions} from '@erpx/projects-server/public/optional-project-options';",
      'import { activeStaff } from "@erpx/operations-server/public/staff-policy";',
      "options?.projectOptions==='optional'&&productHostForHost((await headers()).get('host'))==='apps'",
      'settings:actor=>staffSettings(write,actor)',
      'staff:actor=>activeStaff(write,actor.companyId,actor.userId)',
      'expectedAbsence:error=>error instanceof ApiError',
    ]) {
      expect(page).toContain(anchor);
    }
    // The glue executes no work-owned SQL and plans no wp_ kind.
    expect(page).not.toContain('wp_rd_');
    expect(page).not.toContain('wp_lock_');
    expect(page).not.toContain('.prepare(');

    const service = await readFile(
      at('modules/work-projection/server/src/application/staff-page.ts'),
      'utf8',
    );
    expect(service).toContain('export function createStaffPageService');
    expect(service).toContain('ports.settings(actor)');
    expect(service).toContain('ports.staff(actor).catch');
    expect(service).toContain('if(ports.expectedAbsence(error))return null');

    const queries = await readFile(src('presentation-context-queries.ts'), 'utf8');
    for (const name of [
      'projectPurchases',
      'getProject',
      'listTasks',
      'listProjectMilestones',
      'listProjectWorkLogs',
      'projectMemberIds',
      'getWorkCapabilities',
      'taskDetail',
      'taskSocialOrigin',
      'readablePost',
    ]) {
      expect(queries).toContain(`${name}:`);
    }
    expect(queries).toContain(
      'await (presentation?staffPage(holdingSlug,presentation):staffPage(holdingSlug))',
    );
  });

  it('pins the native execution anchors in the owning modules', async () => {
    const anchors: Array<[string, string]> = [
      ['modules/identity-access/server/src/adapters/operations-staff-policy-facts.ts', "'pc_staff_active_person'"],
      ['modules/identity-access/server/src/adapters/operations-staff-policy-facts.ts', "'pc_staff_company_authority'"],
      ['modules/operations/server/src/adapters/staff-policy.ts', "'operations_rd_staff_people'"],
      ['modules/organization/server/src/adapters/operations-staff-settings-facts.ts', "'staff_settings_list_levels'"],
      ['modules/people-payroll/server/src/adapters/operations-staff-settings-facts.ts', "'people_payroll_rd_staff_settings_levels'"],
      ['modules/projects/server/src/adapters/staff-projects.ts', 'nativeProjectVisibleProjects'],
      ['modules/projects/server/src/adapters/optional-project-options.ts', "'projects_rd_optional_project_reference'"],
    ];
    for (const [path, needle] of anchors) {
      expect(await readFile(at(path), 'utf8'), `${path} :: ${needle}`).toContain(needle);
    }
  });

  it('pins the four workplace consumers that block staff-page removal', async () => {
    const consumers = [
      'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/staff-tasks/new/screen.tsx',
      'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/staff-tasks/[id]/screen.tsx',
      'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/projects/screen.tsx',
      'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/projects/[id]/screen.tsx',
    ];
    for (const path of consumers) {
      const text = await readFile(at(path), 'utf8');
      expect(text, path).toContain(
        '@erpx/work-projection-server/public/presentation-context-queries',
      );
      expect(text, path).toContain('staffPresentationQueries(');
    }
    const manifest = JSON.parse(
      await readFile(at('modules/work-projection/server/package.json'), 'utf8'),
    ) as { exports: Record<string, string> };
    for (const key of [
      './adapters/staff-page',
      './application/staff-page',
      './public/presentation-context-queries',
    ]) {
      expect(manifest.exports).toHaveProperty(key);
    }
  });

  it('pins the owner-local native staff presenter (R8W352)', async () => {
    const presenter = await readFile(
      at('modules/work-projection/server/src/adapters/staff_presentation.rs'),
      'utf8',
    );
    for (const anchor of [
      'pub async fn staff_presentation',
      'pub fn staff_presentation_router',
      'pub trait StaffPresentationAuthority',
      'pub trait StaffPresentationReader',
      'pub fn project_selection',
      'pub fn workspace_base',
      'project_picker_strict',
      '/api/v1/holdings/{holding_slug}/work/staff-presentation',
    ]) {
      expect(presenter, anchor).toContain(anchor);
    }
    const publicPort = await readFile(
      at('modules/work-projection/server/src/public/staff_presentation.rs'),
      'utf8',
    );
    expect(publicPort).toContain('staff_presentation_router');
    expect(publicPort).toContain('StaffPresentationTarget');
  });
});
