import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  PP_RD19_HR_PEOPLE_P_FROM_SQL,
  PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r19-sources';

// Retired test-only/dead-import guard literals now owned by the Rust guard
// registry. Byte-identity oracles only.
const ENGAGEMENT_VERSION_GUARD = 'EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=?)';
const EVAL_DEF_OPEN_GUARD = "EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=? AND version=? AND payload_json::jsonb->>'status'='open')";

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const quoted = (literal: string) => JSON.stringify(literal);
const literals = [
  ENGAGEMENT_VERSION_GUARD,
  PP_RD19_HR_PEOPLE_P_FROM_SQL,
  EVAL_DEF_OPEN_GUARD,
  PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL,
];

describe('People Payroll read-tail r19 byte-identical dedupe', () => {
  test('canonical constants own the exact read-only guard/projection literals', () => {
    expect(PP_RD19_HR_PEOPLE_P_FROM_SQL).toBe('FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p');
    const guards = src('native_guard_sql.rs');
    expect(guards).toContain(`condition: ${quoted(ENGAGEMENT_VERSION_GUARD)},`);
    expect(guards).toContain(`condition: ${quoted(EVAL_DEF_OPEN_GUARD)},`);
    expect(PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL).toBe("EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status='active')");
    for (const sql of literals) {
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('each duplicate family has one shared literal and composed callers with wrappers/binds kept', () => {
    const families = [
      // Sole surviving runtime consumer file (grep-verified): 3 object-key
      // values + 1 import. The former learning-talent caller no longer exists.
      { constant: 'PP_RD19_HR_PEOPLE_P_FROM_SQL', literal: PP_RD19_HR_PEOPLE_P_FROM_SQL, callers: [['identity-snapshot-sources.ts', 3]] as [string, number][] },
      { constant: 'PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL', literal: PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL, callers: [['expense-routing.ts', 1]] as [string, number][] },
    ];
    for (const f of families) {
      for (const [name, count] of f.callers) {
        const s = src(name);
        expect(s, name).not.toContain(quoted(f.literal));
        expect(s.match(new RegExp(f.constant, 'g')) ?? [], name).toHaveLength(count + 1);
      }
    }
    expect(src('leave.ts')).not.toContain('PP_RD19_HR_ENGAGEMENT_VERSION_EXISTS_SQL');
    expect(src('people-directory.ts')).not.toContain('PP_RD19_HR_ENGAGEMENT_VERSION_EXISTS_SQL');
    expect(src('people-evaluation.ts')).not.toContain('PP_RD19_EVAL_DEF_OPEN_EXISTS_SQL');
    expect(src('expense-routing.ts')).toContain('query: PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL, args: [staff.engagement_id, staff.engagement_version]');
    expect(src('identity-snapshot-sources.ts')).toContain('"account_access_hr_people_p_from": PP_RD19_HR_PEOPLE_P_FROM_SQL');
  });

  test('retired guard literals are owned by the native guard plan, not by TS callers', () => {
    const guards = src('native_guard_sql.rs');
    for (const literal of [
      ENGAGEMENT_VERSION_GUARD,
      EVAL_DEF_OPEN_GUARD,
      PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL,
    ]) {
      expect(guards).toContain(`condition: ${quoted(literal)},`);
    }
    const evaluation = src('people-evaluation.ts');
    expect(evaluation).toContain('nativePpGuard("pp_guard_eval_engagement_version"');
    expect(evaluation).toContain('nativePpGuard("pp_guard_eval_def_open"');
    expect(evaluation).toContain('nativePpGuard("pp_guard_eval_active_engagement"');
    expect(evaluation.match(/nativePpGuard\("pp_guard_eval_engagement_version"/g) ?? []).toHaveLength(5);
    expect(evaluation.match(/nativePpGuard\("pp_guard_eval_def_open"/g) ?? []).toHaveLength(4);
    expect(evaluation.match(/nativePpGuard\("pp_guard_eval_active_engagement"/g) ?? []).toHaveLength(2);
    const payroll = src('people-payroll.ts');
    expect(payroll).toContain('nativePpGuard("pp_guard_active_engagement"');
    // The retired constants are gone from these two callers; every guard now
    // resolves through the native plan kind.
    for (const name of ['people-evaluation.ts', 'people-payroll.ts']) {
      const s = src(name);
      for (const constant of literals) {
        const uses = s.split('\n').filter(line => !/^import\s/.test(line) && line.includes(constant));
        expect(uses, `${name} ${constant}`).toHaveLength(0);
      }
    }
  });

  test('the calendar inList helpers import one shared builder; index, appointments and access reads are native', () => {
    const builders = [
      'calendar-leave-facts.ts',
      'calendar-roster-facts.ts', 'calendar-lifecycle-facts.ts',
    ];
    for (const name of builders) {
      const s = src(name);
      expect(s, name).not.toMatch(/import \{ ppRd19InList(?: as inList)? \} from '\.\/pp-read-tail-r19-sources';/);
      expect(s, name).not.toContain('const inList = (expression: string) =>');
      expect(s, name).not.toContain('ppRd19InList');
      expect(s, name).toContain('nativePeoplePayrollReadAll');
    }
    // calendar-appointments-facts.ts now plans the native calendar absence witness.
    const appointments = src('calendar-appointments-facts.ts');
    expect(appointments).toContain('people_payroll_rd_calendar_absence_witness');
    expect(appointments).not.toContain('ppRd19InList');
    expect(appointments).not.toContain('ppRd27CalendarAbsenceSql');
    // calendar-access-facts.ts now runs its people list in the native lane-6
    // owner and keeps no inList import or local helper.
    const access = src('calendar-access-facts.ts');
    expect(access).toContain('nativeCalendarAccessPeople');
    expect(access).not.toContain('ppRd19InList');
    expect(access).not.toContain('const inList = (expression: string) =>');
    // calendar-index-facts.ts read1 now executes in the native lane-6 owner;
    // its read3 projection now plans the native calendar absence witness.
    const index = src('calendar-index-facts.ts');
    expect(index).toContain('people_payroll_rd_calendar_absence_witness');
    expect(index).not.toContain('ppRd19InList');
    expect(index).not.toContain('ppRd27CalendarAbsenceSql');
    expect(index).toContain('nativeCalendarPersonScope');
    expect(index).not.toContain('const inList = (expression: string) =>');
    expect(src('native_read_sql.rs')).toContain('IN (SELECT jsonb_array_elements_text(?::jsonb))');
    expect(access).not.toContain('const idList = (ids: string[]) => JSON.stringify(ids);');
  });

  test('the shared module declares each literal once, or delegates to round-5', () => {
    const s = src('pp-read-tail-r19-sources.ts');
    // Ownership migrated to the Rust-owned JSON contract (r19 native cut):
    // the TS adapter carries no local copy; the JSON owns the bytes once.
    expect(s).not.toContain(quoted(PP_RD19_HR_PEOPLE_P_FROM_SQL));
    expect(src('pp-read-tail-r19-sources.json').split(quoted(PP_RD19_HR_PEOPLE_P_FROM_SQL))).toHaveLength(2);
    for (const literal of [ENGAGEMENT_VERSION_GUARD, EVAL_DEF_OPEN_GUARD]) {
      expect(s).not.toContain(quoted(literal));
    }
    expect(s).not.toContain('ppRd19InList');
    expect(s).not.toContain('IN (SELECT jsonb_array_elements_text(?::jsonb))');
    expect(s).toContain("from './pp-read-tail-round5-sources'");
    expect(s).toContain("ppRdRound5ExistsByIdAndStatus('hr_engagements', 'version', 'active')");
  });

  test('worktree read-only SELECT count stays strictly lower than the recorded 1552 r19 baseline', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1552);
  });
});
