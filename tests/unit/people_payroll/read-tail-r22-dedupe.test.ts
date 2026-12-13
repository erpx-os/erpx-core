import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  PP_RD22_LEAVE_REQUESTS_PROJECTION_SQL,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r22-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const quoted = (literal: string) => JSON.stringify(literal);

// Retired test-only literals now owned by the Rust registries. Byte-identity oracles only.
const ENGAGEMENT_JSONB_AGG = 'SELECT jsonb_agg(to_jsonb(e) ORDER BY e.id) FROM hr_engagements e WHERE e.person_id=p.id AND e.company_id=p.company_id';
const WORKFORCE_SCOPE = 'SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ';
const ACTIVE_PERSON_VERSION_GUARD = "EXISTS(SELECT 1 FROM hr_people WHERE id=? AND company_id=? AND version=? AND status='active' AND merged_into_id IS NULL)";
const ENGAGEMENT_VERSION_GUARD = 'EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=?)';

const literals = [
  ENGAGEMENT_JSONB_AGG,
  PP_RD22_LEAVE_REQUESTS_PROJECTION_SQL,
  WORKFORCE_SCOPE,
  ACTIVE_PERSON_VERSION_GUARD,
  ENGAGEMENT_VERSION_GUARD,
];

describe('People Payroll read-tail r22 byte-identical / parameterized family dedupe', () => {
  test('canonical constants own the exact read-only fragments', () => {
    expect(PP_RD22_LEAVE_REQUESTS_PROJECTION_SQL).toBe('SELECT "id","number","employee_id","company_id","branch_id","start_date","days","handover_note","state","version","created_by","prepared_by","decided_by","decision_note","last_command_id","created_at","updated_at","department_id","person_id","engagement_id","leave_type_id","end_date","start_segment","end_segment","policy_version_id","calculated_units","calculation_snapshot","cancellation_state","evidence_policy_snapshot","evidence_due_at","evidence_version","submitted_at" FROM leave_requests');
    for (const sql of literals) {
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('retired fragments are owned by the Rust read and guard registries, not TS', () => {
    const reads = src('native_read_sql.rs');
    for (const literal of [ENGAGEMENT_JSONB_AGG, WORKFORCE_SCOPE]) {
      expect(reads).toContain(literal);
    }
    const guards = src('native_guard_sql.rs');
    expect(guards).toContain(`condition: ${quoted(ACTIVE_PERSON_VERSION_GUARD)},`);
    expect(guards).toContain(`condition: ${quoted(ENGAGEMENT_VERSION_GUARD)},`);
    const s = src('pp-read-tail-r22-sources.ts');
    for (const name of [
      'PP_RD22_ENGAGEMENT_JSONB_AGG_SQL',
      'PP_RD22_WORKFORCE_SCOPE_SQL',
      'PP_RD22_ACTIVE_PERSON_VERSION_GUARD',
      'PP_RD22_ENGAGEMENT_VERSION_GUARD',
    ]) {
      expect(s).not.toContain(name);
    }
  });

  test('each family has one shared symbol and composed callers keep no local copy', () => {
    const families = [
      { name: 'PP_RD22_LEAVE_REQUESTS_PROJECTION_SQL', literal: PP_RD22_LEAVE_REQUESTS_PROJECTION_SQL, callers: [
        ['last-audit-owner-projection-sources.ts', 1], ['platform-owner-projection-sources.ts', 1],
      ] as [string, number][] },
    ];
    for (const f of families) {
      for (const [name, count] of f.callers) {
        const s = src(name);
        expect(s, name).not.toContain(quoted(f.literal));
        expect(s.match(new RegExp(f.name, 'g')) ?? [], name).toHaveLength(count + 1);
      }
    }
    expect(src('learning-worker-references.ts')).not.toContain('people_payroll_rd_learning_worker_witness');
    expect(src('learning-worker-references.ts')).not.toContain('learningWorkerReferenceWitness');
    expect(src('native_read_sql.rs')).toContain('pub const RD_LEARNING_WORKER_WITNESS: &str = "people_payroll_rd_learning_worker_witness";');
    expect(src('project-worker-references.ts')).toContain('people_payroll_rd_project_worker_reference');
    expect(src('last-audit-owner-projection-sources.ts')).toContain('leave_requests: PP_RD22_LEAVE_REQUESTS_PROJECTION_SQL');
    expect(src('attachment-read.ts')).toContain('identityAccessWorkforceActorScope(database,actor)');
    expect(src('attachment-read.ts')).not.toContain('PP_RD22_WORKFORCE_SCOPE_SQL');
    expect(src('self-service-product-entry.ts')).not.toContain('PP_RD22_WORKFORCE_SCOPE_SQL');
    expect(src('self-service-product-entry.ts')).toContain('people_payroll_rd_self_service_entry_scope_base');
    expect(src('self-service-product-entry.ts')).toContain('people_payroll_rd_self_service_entry_scope_hr');
    expect(src('operations-staff-settings-facts.ts')).toContain('PP_GUARD_EVAL_ENGAGEMENT_COMPANY_VERSION');
  });

  test('retired r22 guards are owned by the native guard plan, not by TS callers', () => {
    const adjustments = src('payroll-adjustments.ts');
    expect(adjustments).toContain('nativePpGuard("pp_guard_adjustment_person"');
    expect(adjustments).not.toContain('PP_RD22_ACTIVE_PERSON_VERSION_GUARD');
    const evaluation = src('people-evaluation.ts');
    expect(evaluation).toContain('nativePpGuard("pp_guard_eval_engagement_company_version"');
    expect(evaluation).not.toContain('PP_RD22_ENGAGEMENT_VERSION_GUARD');
  });

  test('the Rust JSON contract owns the retained fragment once and no retired literal', () => {
    const s = src('pp-read-tail-r22-sources.ts');
    expect(s.split(quoted(PP_RD22_LEAVE_REQUESTS_PROJECTION_SQL))).toHaveLength(1);
    expect(src('pp-read-tail-r22-sources.json').split(quoted(PP_RD22_LEAVE_REQUESTS_PROJECTION_SQL))).toHaveLength(2);
    for (const literal of [ENGAGEMENT_JSONB_AGG, WORKFORCE_SCOPE, ACTIVE_PERSON_VERSION_GUARD]) {
      expect(s).not.toContain(literal);
    }
    expect(s).not.toContain("from './pp-read-tail-round3-sources'");
    expect(s).not.toContain('ppRdRound3ExistsByIdTwoPred');
  });

  test('worktree read-only SELECT count is strictly lower than the recorded 1491 r21 baseline', () => {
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
    expect(total).toBeLessThan(1491);
    expect(total).toBeLessThanOrEqual(1144);
  });
});
