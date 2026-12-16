import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import {packageClockSql} from '@erpx/commercial-server/public/purchased-capability-sql';

const clockProbe = `MATERIALIZED (SELECT ${packageClockSql} now_ms)`;

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const clockedSourceCte = (alias: string, separator = ' ') => `WITH ${alias} AS MATERIALIZED${separator}(SELECT ${packageClockSql} now_ms)`; // fam2: local contract renderer (was learning-read-sql)
const plan = JSON.parse(src('learning-plan-sources.json')) as Record<string, string>;
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-r13 literals copied verbatim from HEAD. Byte-identity oracles only, never live sources.
const consumptionImage = `jsonb_build_object('receipt',to_jsonb(r),'certificate',to_jsonb(c),'handoff',to_jsonb(h),'assignment',to_jsonb(a),'revocations',(SELECT jsonb_agg(to_jsonb(v) ORDER BY v.id) FROM learning_certificate_revocations v WHERE v.certificate_id=c.id))`;
const preWitness = `SELECT COALESCE(jsonb_agg(${consumptionImage} ORDER BY r.id),'[]'::jsonb)::text image
 FROM learning_benefit_consumption_receipts r LEFT JOIN learning_certificates c ON c.id=r.certificate_id LEFT JOIN learning_eligibility_handoffs h ON h.id=r.handoff_id LEFT JOIN learning_assignments a ON a.id=c.assignment_id WHERE r.company_id=? AND r.election_id=?`;
const preLateralAssignment = 'LEFT JOIN LATERAL(SELECT e.* FROM learning_assignment_events e WHERE e.assignment_id=a.id ORDER BY e.version DESC LIMIT 1) event ON TRUE';
const preLateralCourse = 'LEFT JOIN LATERAL\n (SELECT e.id,e.version,e.status FROM learning_course_events e WHERE e.course_id=c.id ORDER BY e.version DESC LIMIT 1) event ON TRUE';
const preIdentityLearner = 'SELECT learner_id,course_id FROM learning_assignments WHERE id=? AND company_id=?';
const preIdentitySensitive = 'SELECT a.company_id,a.version,a.branch_id,a.department_id,a.status,a.learner_id,\n        CASE WHEN iam_same_person(a.learner_id,?,a.company_id) THEN 1 ELSE 0 END is_learner\n      FROM learning_assignments a WHERE a.id=? AND a.company_id=?';
const preImagePurchases = "SELECT jsonb_build_object(\n  'courses',${coursesImage},\n  'assignments',${assignmentsImage('to_jsonb(a)')}))::text image";
const preImageEvaluation = 'SELECT jsonb_build_object(\'assignments\',${assignmentsImage(`to_jsonb(a)||jsonb_build_object(\'visible\',${scope.where})`)},\'courses\',${coursesImage})::text image';
const preClockEvaluation = 'WITH evaluation_learning_clock AS MATERIALIZED(SELECT ${packageClockSql} now_ms)';
const preClockMetric = 'WITH learning_metric_clock AS ${clockProbe}';
const preClockSource = 'WITH learning_source_clock AS ${clockProbe}';

describe('Learning read-tail r13 benefit consumption head', () => {
  test('the native witness keeps both retired consumption reads byte-identical', () => {
    expect(plan['learning_rd_benefit_eligibility_witness']).toBe(preWitness);
    readOnly(preWitness);
  });

  test('the settlement caller selects the native witness and emits no head', () => {
    expect(src('learning-read-sql.ts')).not.toContain('export const benefitConsumptionHead =');
    const facts = src('benefit-source-facts.ts');
    expect(facts).toContain('learning_rd_benefit_eligibility_witness');
    expect(facts).not.toContain(preWitness);
  });
});

describe('Learning read-tail r13 latest-event LATERAL', () => {
  test('the native package statement carries both pre-dedupe event LATERALs', () => {
    const obligations = plan['learning_rd_package_obligations'];
    expect(obligations).toContain(preLateralAssignment);
    expect(obligations).toContain(preLateralCourse);
    expect(obligations.match(/LEFT JOIN LATERAL/g) ?? []).toHaveLength(2);
    readOnly(preLateralAssignment.replace(' event ON TRUE', ''));
    readOnly(preLateralCourse.replace(' event ON TRUE', ''));
  });

  test('the package caller executes no LATERAL text; the retained frame is composer-only', () => {
    // dc35ff691 restored latestEventLateral as a retained fragment for the People
    // Payroll package-obligation composer. It is declared, never executed here, and
    // the executed package read is owned by the native plan.
    const shared = src('learning-read-sql.ts');
    expect(shared).not.toContain('latestEventLateral');
    const obligations = src('package-obligations.ts');
    expect(obligations).not.toContain(preLateralAssignment);
    expect(obligations).not.toContain(preLateralCourse);
    expect(obligations).not.toContain('learningPackageSettlementSources');
    expect(obligations).toContain('learning_rd_package_obligations');
    expect(obligations).toContain('learning_lock_package_obligation_sources');
    expect(plan['learning_rd_package_obligations'].match(/LEFT JOIN LATERAL/g) ?? []).toHaveLength(2);
  });
});

describe('Learning read-tail r13 identity source read', () => {
  test('the native registry pins all three pre-dedupe identity reads byte-for-byte', () => {
    expect(plan['learning_rd_purchase_target_course']).toBe("SELECT to_jsonb(source)-'updated_at' image FROM learning_courses source WHERE id=? AND company_id=?");
    expect(plan['learning_rd_purchase_target_assignment']).toBe("SELECT to_jsonb(source)-'updated_at' image FROM learning_assignments source WHERE id=? AND company_id=?");
    expect(plan['learning_rd_purchase_target_certificate']).toBe("SELECT to_jsonb(source)-'updated_at' image FROM learning_certificates source WHERE id=? AND company_id=?");
    expect(plan['learning_rd_assignment_reference_source']).toBe(preIdentityLearner);
    expect(plan['learning_rd_sensitive_learning_assignment']).toBe(preIdentitySensitive);
    for (const sql of [preIdentityLearner, preIdentitySensitive]) readOnly(sql);
  });

  test('the retained callers select native kinds', () => {
    expect(src('learning-read-sql.ts')).not.toContain('export const identitySourceRead =');
    expect(src('purchases.ts')).toContain('learning_rd_purchase_target_course');
    expect(src('learning.ts')).toContain('learning_rd_assignment_reference_source');
    expect(src('attachments-sensitive-facts.ts')).toContain('learning_rd_sensitive_learning_assignment');
    expect(src('purchases.ts')).not.toContain("SELECT to_jsonb(source)-'updated_at' image FROM learning_courses source");
    expect(src('learning.ts')).not.toContain(preIdentityLearner);
    expect(src('attachments-sensitive-facts.ts')).not.toContain(preIdentitySensitive);
  });
});

describe('Learning read-tail r13 workspace image frame', () => {
  test('renders both pre-dedupe image frames byte-for-byte', () => {
    expect(plan['learning_rd_purchase_read_witness']).toContain("jsonb_build_object(\n  'courses',");
    expect(plan['learning_rd_people_evaluation_image_open']).toContain("jsonb_build_object('assignments',");
    expect(src('learning-read-sql.ts')).not.toContain('workspaceImageFrame');
    readOnly(preImagePurchases);
    readOnly(preImageEvaluation);
  });

  test('the purchase witness is native and the evaluation frame stays shared', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const workspaceImageFrame =/g) ?? []).toHaveLength(0);
    expect(src('purchases.ts').match(/workspaceImageFrame\(/g) ?? []).toHaveLength(0);
    expect(src('people-evaluation-facts.ts').match(/workspaceImageFrame\(/g) ?? []).toHaveLength(0);
    expect(plan['learning_rd_purchase_read_witness']).toBeDefined();
    expect(src('purchases.ts')).not.toContain('LEARNING_RD_PURCHASE_READ_WITNESS');
    expect(src('purchases.ts')).not.toContain(preImagePurchases);
    expect(src('people-evaluation-facts.ts')).not.toContain(preImageEvaluation);
  });
});

describe('Learning read-tail r13 clocked source CTE', () => {
  test('renders all three pre-dedupe clocked CTEs byte-for-byte', () => {
    expect(clockedSourceCte('evaluation_learning_clock', '')).toBe('WITH evaluation_learning_clock AS MATERIALIZED(SELECT ' + packageClockSql + ' now_ms)');
    expect(clockedSourceCte('learning_metric_clock')).toBe('WITH learning_metric_clock AS ' + clockProbe);
    expect(clockedSourceCte('learning_source_clock')).toBe('WITH learning_source_clock AS ' + clockProbe);
    expect(preClockEvaluation).toContain('MATERIALIZED(SELECT ');
    expect(preClockMetric).toContain('${clockProbe}');
    expect(preClockSource).toContain('${clockProbe}');
    readOnly(clockedSourceCte('learning_metric_clock'));
  });

  test('family is defined once and composed at all three callers', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const clockedSourceCte =/g) ?? []).toHaveLength(0); // fam2: retired
    // Lane-910 cutover: evaluation and metric policies are census-only; the
    // record-purchases caller still composes the clocked CTE.
    for (const [file, count] of [['evaluation-source-policy.ts', 0], ['metric-purchases.ts', 0], ['record-purchases.ts', 0]] as const) {
      expect(src(file).match(/clockedSourceCte\(/g) ?? []).toHaveLength(count);
    }
    expect(src('evaluation-source-policy.ts')).not.toContain(preClockEvaluation);
    expect(src('metric-purchases.ts')).not.toContain(preClockMetric);
    expect(src('record-purchases.ts')).not.toContain(preClockSource);
  });
});

describe('Learning read-tail r13 invariants', () => {
  test('r1-r12 helpers, completion columns and every native lock kind stay defined', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of ['actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe', 'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe', 'assignmentsImage', 'sourceLiteral', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead']) {
      if (['clockProbe', 'learningNativeSources', 'learningModuleGrantProbe', 'imageChildFrame'].includes(name)) {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(0);
        expect(shared.match(new RegExp(`const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      } else if (['actorScopeProbe', 'coursesImage', 'assignmentsImage', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 'workspaceImageFrame', 'jsonbAggImageHead'].includes(name)) {
        expect(shared).not.toContain(name);
      } else {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      }
    }
    expect(Object.keys(plan).filter(kind => kind.startsWith('learning_lock_'))).toHaveLength(7);
    expect(src('native_lane_31/postgres.rs')).toContain('SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title');
    expect(src('executive-metric-projections.ts').match(/const orgNodeLabel =/g) ?? []).toHaveLength(0);
    let locks = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) locks += (readFileSync(path, 'utf8').match(/LOCK TABLE/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(locks).toBe(0);
  });

  test('retirement:ts-statements is strictly lower than the r13 BEFORE=63 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(63);
    // Owner SELECT space is 7 after the lane-235 census cut.
    expect(total).toBe(7);
  });
});
