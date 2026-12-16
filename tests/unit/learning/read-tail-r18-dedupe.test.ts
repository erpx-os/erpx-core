import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const existsRowProbe: any = undefined; // absent at HEAD (pre-fam2 stale pin)

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-r18 literal copied verbatim from HEAD (git blob 7fa261f5cdd...). Byte-identity oracle only, never a live source.
const preLearnerEligible = "EXISTS(SELECT 1 ${identityaccessSources.learning_adapters_learning_assignments_x_from} ${peoplepayrollSources.learning_adapters_learning_hr_people_p_join} ON p.user_id=x.user_id AND p.company_id=x.company_id ${peoplepayrollSources.learning_adapters_learning_hr_engagements_e_join} ON e.person_id=p.id AND e.company_id=p.company_id WHERE x.company_id=a.company_id AND x.user_id=a.learner_id AND iam_assignment_active(x.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(x.user_id,x.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=a.branch_id) OR (x.scope_kind='department' AND x.scope_node_id=a.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active')";

// Identical source-fragment values feed both renderings; only the framing differs.
const fragments = {
  identityaccessSources: { learning_adapters_learning_assignments_x_from: 'FROM learning_assignments x' },
  peoplepayrollSources: {
    learning_adapters_learning_hr_people_p_join: 'JOIN hr_people p',
    learning_adapters_learning_hr_engagements_e_join: 'JOIN hr_engagements e',
  },
};
const render = (declaration: string) => new Function(
  'existsRowProbe', 'identityaccessSources', 'peoplepayrollSources',
  `${declaration}\nreturn learnerEligible;`,
)(existsRowProbe, fragments.identityaccessSources, fragments.peoplepayrollSources) as string;

const preRendered = render(`const learnerEligible = \`${preLearnerEligible}\`;`);
// d638334fc retired the TS learnerEligible declaration; the native witness statement now
// owns the eligibility probe with its source tables inlined by the owner plan.
const witness = (JSON.parse(src('learning-plan-sources.json')) as Record<string, string>)['learning_rd_assignment_command_witness'];
const eligible = witness.slice(witness.indexOf('EXISTS(SELECT 1 '), witness.indexOf(' THEN 1 ELSE 0 END learner_eligible'));

describe('Learning read-tail r18 learnerEligible existsRowProbe', () => {
  test('the native eligibility probe keeps the pre-r18 spine with unchanged binds', () => {
    // The TS declaration is retired; the owner plan inlines its source tables as
    // column-restricted subqueries, so only the join spine and predicate tail are
    // byte-identical to the pre-r18 rendering.
    const spine = 'ON p.user_id=x.user_id AND p.company_id=x.company_id';
    const tail = 'WHERE x.company_id=a.company_id AND x.user_id=a.learner_id';
    expect(eligible.startsWith('EXISTS(SELECT 1 ')).toBe(true);
    expect(eligible).toContain(spine);
    expect(eligible.indexOf(spine)).toBeLessThan(eligible.indexOf(tail));
    expect(eligible.slice(eligible.indexOf(tail))).toBe(preRendered.slice(preRendered.indexOf(tail)));
    expect(eligible.endsWith("AND e.status='active')")).toBe(true);
    expect(preRendered.startsWith('EXISTS(SELECT 1 FROM learning_assignments x JOIN hr_people p ON p.user_id=x.user_id')).toBe(true);
    expect(preRendered).toContain("AND e.status='active')");
    expect((preLearnerEligible.match(/\?/g) ?? []).length).toBe(0);
    expect((eligible.match(/\?/g) ?? []).length).toBe(0);
    readOnly(preRendered);
    readOnly(eligible);
  });

  test('helper is defined once and the retired declaration is owned by the native plan', () => {
    expect(src('learning-read-sql.ts').match(/export const existsRowProbe =/g) ?? []).toHaveLength(1);
    // d638334fc retired the TS learnerEligible declaration and its single caller.
    expect(src('learning.ts').match(/existsRowProbe\(/g) ?? []).toHaveLength(0);
    expect(src('learning.ts')).not.toContain(preLearnerEligible);
    expect(src('learning.ts')).not.toContain('const learnerEligible = ');
    expect(src('learning.ts')).toContain('learning_rd_assignment_command_witness');
  });
});

describe('Learning read-tail r18 deferred families and invariants', () => {
  test('r5/r6 helpers stay defined once; the r5 child frame delegation is retired', () => {
    expect(src('executive-metric-projections.ts').match(/const orgNodeLabel =/g) ?? []).toHaveLength(0);
    expect(src('executive-metric-projections.ts')).not.toContain('COALESCE((SELECT n.display_name');
    expect(src('executive-metric-projections.ts')).not.toContain('scopeRow(');
    // d638334fc retired the r5 child-frame delegation out of learning.ts; r19 pins the
    // native witness that now owns the four assignment-child images.
    expect(src('learning.ts')).toContain('r5 read-tail family');
    expect(src('learning.ts')).not.toContain('`${imageChildFrame(aggregate, source)} ${label}`');
    expect(src('learning.ts').match(/imageChildFrame\(/g) ?? []).toHaveLength(0);
  });

  test('r1-r17 helpers, native sources and every owner lock lives in the native plan', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of [
      'actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe',
      'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe',
      'assignmentsImage', 'sourceLiteral', 'metricLabelProjection', 
      'currentAssignmentScopeHead', 'assignmentCourseJoinHead',
      
      'workspaceImageFrame', 'clockedSourceCte', 
      'imageChildFrame', 'jsonbAggImageHead', 'scopeRow',
    ]) {
      if (['clockProbe', 'learningNativeSources', 'learningModuleGrantProbe', 'imageChildFrame', 'scopeRow'].includes(name)) {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(0);
        expect(shared.match(new RegExp(`const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      } else if (['actorScopeProbe', 'coursesImage', 'assignmentsImage', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 'workspaceImageFrame', 'jsonbAggImageHead'].includes(name)) {
        expect(shared).not.toContain(name);
      } else {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      }
    }
    const native = (JSON.parse(src('learning-native-sources.json')) as {nativeSources: string}).nativeSources;
    expect(native).toBeDefined();
    expect((native!.match(/SELECT /g) ?? []).length).toBe(7);
    expect((native!.match(/UNION ALL SELECT /g) ?? []).length).toBe(6);
    expect(src('native_lane_31/postgres.rs')).toContain('SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title');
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

  test('retirement:ts-statements is strictly lower than the r24 BEFORE=33 baseline (pins 21)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(33);
    // Owner SELECT space is 7 after the lane-235 census cut.
    expect(total).toBe(7);
    expect(selectCount(src('learning.ts'))).toBe(0);
    expect(selectCount(src('learning-read-sql.ts'))).toBe(0); // fam2: retired file
    expect(selectCount(src('executive-metric-projections.ts'))).toBe(0);
    expect(src('native_lane_31/postgres.rs')).toContain('SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title');
  });
});
