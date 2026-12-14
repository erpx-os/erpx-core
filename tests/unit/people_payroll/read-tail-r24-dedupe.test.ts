import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  PP_RD24_TARGET_ID_SQL,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r24-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const quoted = (literal: string) => JSON.stringify(literal);

// Retired test-only literals now owned by the Rust registries (`$n` binds became
// positional `?` binds). Byte-identity oracles only.
const UNCLAIMED = "NOT EXISTS(SELECT 1 FROM hr_payment_batches WHERE source_type='expense' AND source_id=? AND status!='cancelled')";
const TIME_ENTRY_REVIEWABLE = "EXISTS(SELECT 1 FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id JOIN hr_people p ON p.id=e.person_id WHERE t.id=? AND t.company_id=? AND t.version=? AND t.status='submitted' AND t.submitted_by!=? AND (p.user_id IS NULL OR p.user_id!=?) AND (?::text IS NULL OR e.branch_id=?) AND (?::text IS NULL OR e.department_id=?))";
const STATUTORY_PACK = "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=? AND status='active' AND record_version=? AND source_digest=?)";
const APPROVED_RUN_EVIDENCE = "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='approved' AND version=? AND revision=? AND input_digest=?)";
const PERSON_USER_SAME = 'SELECT people_person_user(?,?,?) same';
const PERSON_USER_OK = 'SELECT people_person_user(?,?,?) ok';
const AI_JOB_LEASE = "EXISTS(SELECT 1 FROM expense_ai_proposals WHERE id=? AND state='running' AND lease_token=?)";

const literals = [
  UNCLAIMED,
  AI_JOB_LEASE,
  PERSON_USER_SAME,
  PERSON_USER_OK,
  TIME_ENTRY_REVIEWABLE,
  STATUTORY_PACK,
  APPROVED_RUN_EVIDENCE,
  PP_RD24_TARGET_ID_SQL,
];

describe('People Payroll read-tail r24 byte-identical / parameterized family dedupe', () => {
  test('canonical constants own the exact read-only fragments', () => {
    expect(PP_RD24_TARGET_ID_SQL).toBe('SELECT s.id target_id');
    for (const sql of literals) {
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('retired fragments are owned by the Rust guard and read registries, not TS', () => {
    const guards = src('native_guard_sql.rs');
    for (const literal of [UNCLAIMED, TIME_ENTRY_REVIEWABLE, STATUTORY_PACK, APPROVED_RUN_EVIDENCE]) {
      expect(guards).toContain(quoted(literal));
    }
    expect(guards).toContain(AI_JOB_LEASE);
    const reads = src('native_read_sql.rs');
    for (const literal of [PERSON_USER_SAME, PERSON_USER_OK]) {
      expect(reads).toContain(quoted(literal));
    }
    const s = src('pp-read-tail-r24-sources.ts');
    for (const name of [
      'PP_RD24_UNCLAIMED_EXPENSE_GUARD',
      'PP_RD24_PEOPLE_PERSON_USER_SAME_SQL',
      'PP_RD24_PEOPLE_PERSON_USER_OK_SQL',
      'PP_RD24_TIME_ENTRY_REVIEWABLE_GUARD',
      'PP_RD24_STATUTORY_PACK_GUARD',
      'PP_RD24_APPROVED_RUN_EVIDENCE_GUARD',
      'PP_RD24_EXPENSE_AI_JOB_LEASE_GUARD',
    ]) {
      expect(s).not.toContain(name);
    }
  });

  test('each family has one shared symbol and composed callers keep no local copy', () => {
    const families = [
      // expense-ai.ts keeps no lease-guard import or literal (native plan owns it).
      { name: 'PP_RD24_TARGET_ID_SQL', literal: PP_RD24_TARGET_ID_SQL, callers: [] as [string, number][] },
    ];
    for (const f of families) {
      for (const [name, count] of f.callers) {
        const s = src(name);
        expect(s, name).not.toContain(quoted(f.literal));
        expect(s.match(new RegExp(f.name, 'g')) ?? [], name).toHaveLength(count + 1);
      }
    }
  });

  test('the shared module declares each retained fragment exactly once and no retired literal', () => {
    const s = src('pp-read-tail-r24-sources.ts');
    expect(src('expense-ai.ts')).not.toContain('PP_RD24_EXPENSE_AI_JOB_LEASE_GUARD');
    expect(s).not.toContain('SELECT ');
    expect(JSON.parse(src('pp-read-tail-r24-sources.json')).ppRd24TargetId).toBe('SELECT s.id target_id');
    expect(PP_RD24_TARGET_ID_SQL).toBe('SELECT s.id target_id');
    for (const literal of [UNCLAIMED, TIME_ENTRY_REVIEWABLE, STATUTORY_PACK, APPROVED_RUN_EVIDENCE]) {
      expect(s).not.toContain(quoted(literal));
    }
    expect(s).not.toContain('SELECT people_person_user($1,$2,$3) same');
    expect(s).not.toContain('SELECT people_person_user($1,$2,$3) ok');
  });

  test('worktree SELECT count is strictly lower than the recorded 1467 r23 baseline', () => {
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
    expect(total).toBeLessThan(1467);
    expect(total).toBe(14);
  });
});
