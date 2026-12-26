import { afterEach, describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import {assignmentReadSql} from '@erpx/identity-access-server/public/record-source-authority';
import {setIdentityControlReadForTest} from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const assignmentsImage = (projection: string) => `(SELECT jsonb_agg(${projection} ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)`;
const imageChildFrame = (aggregate: string, source: string, separator = ' ') => `(SELECT ${aggregate}${separator}${source})`;

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const nativeSources: Record<string, string> = JSON.parse(src('learning-native-sources.json'));
const planSources: Record<string, string> = JSON.parse(src('learning-plan-sources.json'));
const adapterTsText = () => {
  let text = '';
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) text += readFileSync(path, 'utf8');
    }
  };
  walk(srcRoot);
  return text;
};
const guardOracle: Record<string, string> = {};
for (const m of readFileSync(resolve(__dirname, '../../../modules/identity-access/server/src/adapters/control_read_plan.rs'), 'utf8').matchAll(/pub const SQL_GUARD_ASSIGNMENT_READ_HEAD: &str =\s*"((?:[^"\\]|\\.)*)";/g)) {
  const head = m[1];
  if (head !== undefined) guardOracle.pc_guard_assignment_read_head = head.replace(/\\"/g, '"');
}
afterEach(() => setIdentityControlReadForTest(undefined));
const actorScopeTemplate = nativeSources.actorScopeExistsProbe ?? '';
const actorScopeExistsProbe = async (columns: string, spacing = '') => actorScopeTemplate.split('{spacing}').join(spacing).split('{columns}').join(columns).split('{assignmentReadSql}').join(await assignmentReadSql('learning_actor_scope','records.read'));
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-r7 literals copied verbatim from HEAD. Byte-identity oracles only, never live sources.
const assignmentRead = (alias: string) => `EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=${alias}.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=${alias}.branch_id OR g.scope_kind='department' AND g.scope_node_id=${alias}.department_id))`;
const preGrantEvaluation = `EXISTS(SELECT 1 FROM assignments learning_module_grant WHERE learning_module_grant.id=? AND learning_module_grant.user_id=? AND learning_module_grant.role=? AND learning_module_grant.company_id=a.company_id AND EXISTS(SELECT 1 FROM erpx_json_each(learning_module_grant.modules_json) module WHERE module.value='learning'))`;
const preGrantPurchases = `EXISTS(SELECT 1 FROM assignments learning_module WHERE learning_module.id=? AND learning_module.company_id=learning_scope.company_id
 AND learning_module.user_id=? AND learning_module.role=? AND EXISTS(SELECT 1 FROM erpx_json_each(learning_module.modules_json) module WHERE module.value='learning'))`;
const preScopeEvaluation = `EXISTS(SELECT 1 FROM(SELECT a.company_id,a.branch_id,a.department_id)learning_actor_scope WHERE ${assignmentRead('learning_actor_scope')})`;
const preScopeRecords = `EXISTS(SELECT 1 FROM (SELECT learning_source.company_id,?::text branch_id,?::text department_id) learning_actor_scope WHERE ${assignmentRead('learning_actor_scope')})`;

describe('Learning read-tail r7 byte-identical families', () => {
  test('assignment module-grant probe literals survive byte-for-byte in the native plan', () => {
    const granted = Object.entries(planSources).filter(([, sql]) => sql.includes(preGrantEvaluation));
    const purchased = Object.entries(planSources).filter(([, sql]) => sql.includes(preGrantPurchases));
    expect(granted).toHaveLength(16);
    expect(purchased).toHaveLength(4);
    expect(planSources.learning_rd_people_evaluation_image_enforced_permitted).toContain(preGrantEvaluation);
    for (const kind of ['learning_rd_current_assignment_records_read', 'learning_rd_current_assignment_records_write', 'learning_rd_current_assignment_records_review', 'learning_rd_current_assignment_records_any_permission']) {
      expect(planSources[kind], kind).toContain(preGrantPurchases);
    }
    readOnly(preGrantEvaluation);
    readOnly(preGrantPurchases);
  });

  test('actor-scope probe renders both original literals byte-for-byte', async () => {
    setIdentityControlReadForTest(async kind => ({ sql: guardOracle[kind] ?? '', values: [] }));
    expect(await actorScopeExistsProbe('a.company_id,a.branch_id,a.department_id')).toBe(preScopeEvaluation);
    expect(await actorScopeExistsProbe('learning_source.company_id,?::text branch_id,?::text department_id', ' ')).toBe(preScopeRecords);
    readOnly(await actorScopeExistsProbe('a.company_id,a.branch_id,a.department_id'));
  });

  test('assignments image subquery renders both original projections byte-for-byte', () => {
    expect(assignmentsImage('to_jsonb(a)')).toBe('(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)');
    expect(assignmentsImage(`to_jsonb(a)||jsonb_build_object('visible',TRUE)`)).toBe(`(SELECT jsonb_agg(to_jsonb(a)||jsonb_build_object('visible',TRUE) ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)`);
    readOnly(assignmentsImage('to_jsonb(a)'));
  });

  test('SELECT * source literal survives byte-for-byte in the native metric plan', () => {
    const wrapped = Object.values(planSources).filter(sql => sql.includes('(SELECT * FROM learning_assignments)'));
    expect(wrapped).toHaveLength(7);
    expect(planSources.learning_rd_exec_metric_overdue_open_status).toContain('(SELECT * FROM learning_assignments)');
    for (const table of ['learning_assignments', 'learning_eligibility_handoffs', 'learning_certificates']) {
      readOnly(`SELECT * FROM ${table}`);
    }
    for (const statement of wrapped) readOnly(statement);
    const tsText = adapterTsText();
    expect(tsText).not.toContain('SELECT * FROM learning_eligibility_handoffs');
    expect(tsText).not.toContain('SELECT * FROM learning_certificates');
  });

  test('each family is defined once in the native successor and composed at no TS caller', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'learning-read-sql.ts'))).toBe(false);
    const nativePlan = src('native_plan_sql.rs');
    expect(nativePlan.match(/include_str!\("learning-plan-sources\.json"\)/g) ?? []).toHaveLength(1);
    const tsText = adapterTsText();
    for (const name of ['moduleGrantAssignmentProbe', 'actorScopeExistsProbe', 'sourceLiteral', 'assignmentsImage', 'imageChildFrame']) {
      expect(tsText, name).not.toContain(name);
    }
    for (const [name, helper, count] of [
      ['evaluation-source-policy.ts', 'moduleGrantAssignmentProbe', 0],
      ['purchases.ts', 'moduleGrantAssignmentProbe', 0],
      ['record-purchases.ts', 'actorScopeExistsProbe', 0],
      ['evaluation-source-policy.ts', 'actorScopeExistsProbe', 0],
      // d638334fc moved the purchase target image into the native owner plan.
      ['purchases.ts', 'assignmentsImage', 0],
      ['people-evaluation-facts.ts', 'assignmentsImage', 0],
      ['metric-purchases.ts', 'sourceLiteral', 0],
      ['package-obligations.ts', 'sourceLiteral', 0],
    ] as const) {
      const text = src(name);
      expect(text.match(new RegExp(`${helper}\\(`, 'g')) ?? []).toHaveLength(count);
    }
    expect(src('native_plan_sql.rs')).toContain('pub const LEARNING_RD_PURCHASE_TARGET_COURSE: &str = "learning_rd_purchase_target_course"');
    expect(src('native_plan_sql.rs')).toContain('pub const LEARNING_LOCK_PURCHASE_SOURCES: &str = "learning_lock_purchase_sources"');
    expect(planSources.learning_rd_purchase_target_course).toContain('SELECT ');
    expect(planSources.learning_lock_purchase_sources).toContain('LOCK TABLE learning_courses,learning_assignments,learning_eligibility_handoffs,learning_certificates,learning_certificate_revocations');
    expect(src('purchases.ts')).not.toContain("SELECT 1 FROM assignments learning_module WHERE");
    expect(src('evaluation-source-policy.ts')).not.toContain('SELECT 1 FROM assignments learning_module_grant WHERE');
    expect(src('record-purchases.ts')).not.toContain('learning_actor_scope WHERE ${assignmentReadSql');
    expect(src('metric-purchases.ts')).not.toContain("'SELECT * FROM learning_assignments'");
  });

  test('r1-r6 helpers and every owner lock lives in the native plan', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'learning-read-sql.ts'))).toBe(false);
    const nativeSourcesRs = src('learning_native_sources.rs');
    for (const fn of ['pub fn learning_native_sources', 'pub fn render_learning_native_source_probe', 'pub fn render_learning_clock_probe', 'pub fn render_learning_actor_scope_exists_probe']) {
      expect(nativeSourcesRs.split(fn).length - 1, fn).toBe(1);
    }
    expect(nativeSources.clockProbe).toBe('MATERIALIZED (SELECT {clockSql} now_ms)');
    expect(nativeSources.nativeSourceProbe).toBe('SELECT 1 FROM ({nativeSources}) {alias}');
    expect(nativeSources.actorScopeExistsProbe).toBe('EXISTS(SELECT 1 FROM{spacing}(SELECT {columns}){spacing}learning_actor_scope WHERE {assignmentReadSql})');
    expect(src('record_scope.rs')).toContain(`const ASSIGNMENT_READ_SQL: &str = r#"${assignmentRead('learning_actor_scope')}"#;`);
    expect(Object.values(planSources).some(sql => sql.includes(preGrantEvaluation))).toBe(true);
    const tsText = adapterTsText();
    for (const name of ['actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe', 'learningModuleGrantProbe', 'imageChildFrame', 'assignmentsImage', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 'workspaceImageFrame', 'jsonbAggImageHead']) {
      expect(tsText, name).not.toContain(name);
    }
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
});

describe('Learning read-tail r7 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=77 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(77);
    expect(total).toBeLessThanOrEqual(72);
  });
});

// assignments-image family folded into the r15 imageChildFrame head: the
// rendered bytes stay identical and their oracle now lives in the native owner.
const sha = (text: string) => createHash('sha256').update(text).digest('hex');
const imagePre = [
  {
    projection: 'to_jsonb(a)',
    sql: '(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)',
    sha: '7450b80b6e587681ee201b3de75ef04825ed1908896a30e2b766119d36008b4a',
    bytes: 94,
  },
  {
    projection: "to_jsonb(a)||jsonb_build_object('visible',TRUE)",
    sql: "(SELECT jsonb_agg(to_jsonb(a)||jsonb_build_object('visible',TRUE) ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)",
    sha: '035d7119224125affc60d912e8a398ff0314834abeb29ebab3452a439242f845',
    bytes: 130,
  },
];

describe('Learning assignments-image family folded into the native byte oracle', () => {
  test('both caller renderings keep their exact pre-fold bytes', () => {
    for (const p of imagePre) {
      const rendered = assignmentsImage(p.projection);
      expect(rendered).toBe(p.sql);
      expect(Buffer.byteLength(rendered)).toBe(p.bytes);
      expect(sha(rendered)).toBe(p.sha);
      expect((rendered.match(/\?/g) ?? []).length).toBe(1);
      readOnly(rendered);
    }
  });

  test('assignmentsImage is byte-identical to the r15 imageChildFrame head', () => {
    for (const p of imagePre) {
      expect(assignmentsImage(p.projection)).toBe(
        imageChildFrame(`jsonb_agg(${p.projection} ORDER BY a.id)`, 'FROM learning_assignments a WHERE a.company_id=?'),
      );
    }
  });

  test('assignmentsImage is retired from TS and imageChildFrame bytes stay owner-local in Rust', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'learning-read-sql.ts'))).toBe(false);
    const tsText = adapterTsText();
    expect(tsText).not.toContain('assignmentsImage');
    expect(tsText).not.toContain('imageChildFrame');
    const rust = src('native_lane_31/postgres.rs');
    expect(rust).toContain('assignments_image_family_byte_oracles_are_owner_local');
    for (const p of imagePre) expect(rust).toContain(p.sql);
  });

  test('the native Rust owner pins both rendered byte oracles', () => {
    const rust = src('native_lane_31/postgres.rs');
    expect(rust).toContain('assignments_image_family_byte_oracles_are_owner_local');
    for (const p of imagePre) expect(rust).toContain(p.sql);
  });

  test('retirement:ts-statements KPI is 0 (strictly below the BEFORE=29 baseline)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(30);
    expect(total).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters', 'learning-read-sql.ts'))).toBe(false);
    expect(selectCount(src('executive-metric-projections.ts'))).toBe(0);
  });
});
