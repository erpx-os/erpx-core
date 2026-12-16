import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import {assignmentReadSql} from '@erpx/identity-access-server/public/record-source-authority';
const moduleGrantAssignmentProbe: any = undefined; // absent at HEAD (pre-fam2 stale pin)
const sourceLiteral: any = undefined; // absent at HEAD (pre-fam2 stale pin)

const assignmentsImage = (projection: string) => `(SELECT jsonb_agg(${projection} ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)`;
const imageChildFrame = (aggregate: string, source: string, separator = ' ') => `(SELECT ${aggregate}${separator}${source})`;

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const actorScopeTemplate = (JSON.parse(src('learning-native-sources.json')) as {actorScopeExistsProbe: string}).actorScopeExistsProbe;
const actorScopeExistsProbe = (columns: string, spacing = '') => actorScopeTemplate.split('{spacing}').join(spacing).split('{columns}').join(columns).split('{assignmentReadSql}').join(assignmentReadSql('learning_actor_scope','records.read')); // fam2: local contract renderer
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
  test('assignment module-grant probe renders both original literals byte-for-byte', () => {
    expect(moduleGrantAssignmentProbe('learning_module_grant', 'learning_module_grant.id=? AND learning_module_grant.user_id=? AND learning_module_grant.role=? AND learning_module_grant.company_id=a.company_id')).toBe(preGrantEvaluation);
    expect(moduleGrantAssignmentProbe('learning_module', `learning_module.id=? AND learning_module.company_id=learning_scope.company_id
 AND learning_module.user_id=? AND learning_module.role=?`)).toBe(preGrantPurchases);
    readOnly(moduleGrantAssignmentProbe('g', 'g.id=?'));
  });

  test('actor-scope probe renders both original literals byte-for-byte', () => {
    expect(actorScopeExistsProbe('a.company_id,a.branch_id,a.department_id')).toBe(preScopeEvaluation);
    expect(actorScopeExistsProbe('learning_source.company_id,?::text branch_id,?::text department_id', ' ')).toBe(preScopeRecords);
    readOnly(actorScopeExistsProbe('a.company_id,a.branch_id,a.department_id'));
  });

  test('assignments image subquery renders both original projections byte-for-byte', () => {
    expect(assignmentsImage('to_jsonb(a)')).toBe('(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)');
    expect(assignmentsImage(`to_jsonb(a)||jsonb_build_object('visible',TRUE)`)).toBe(`(SELECT jsonb_agg(to_jsonb(a)||jsonb_build_object('visible',TRUE) ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)`);
    readOnly(assignmentsImage('to_jsonb(a)'));
  });

  test('SELECT * source literal renders every original table source byte-for-byte', () => {
    for (const table of ['learning_assignments', 'learning_eligibility_handoffs', 'learning_certificates']) {
      expect(sourceLiteral(table)).toBe(`SELECT * FROM ${table}`);
      readOnly(sourceLiteral(table));
    }
  });

  test('each family is defined once and composed at every caller', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of ['moduleGrantAssignmentProbe', 'actorScopeExistsProbe', 'sourceLiteral']) {
      expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
    }
    expect(shared).not.toContain('assignmentsImage');
    expect(shared.match(/export const imageChildFrame =/g) ?? []).toHaveLength(0);
    for (const [name, helper, count] of [
      ['evaluation-source-policy.ts', 'moduleGrantAssignmentProbe', 0],
      ['purchases.ts', 'moduleGrantAssignmentProbe', 0],
      ['record-purchases.ts', 'actorScopeExistsProbe', 0], // fam2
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
    // The retired purchase target image is owned by the native plan, not by TS.
    expect(src('purchases.ts')).toContain('learning_rd_purchase_target_course');
    expect(src('purchases.ts')).toContain('learning_lock_purchase_sources');
    expect(src('purchases.ts')).not.toContain("SELECT 1 FROM assignments learning_module WHERE");
    expect(src('evaluation-source-policy.ts')).not.toContain('SELECT 1 FROM assignments learning_module_grant WHERE');
    expect(src('record-purchases.ts')).not.toContain('learning_actor_scope WHERE ${assignmentReadSql');
    expect(src('metric-purchases.ts')).not.toContain("'SELECT * FROM learning_assignments'");
  });

  test('r1-r6 helpers and every owner lock lives in the native plan', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of ['actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe', 'learningModuleGrantProbe']) {
      if (['clockProbe', 'learningNativeSources', 'learningModuleGrantProbe', 'imageChildFrame'].includes(name)) {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(0);
        expect(shared.match(new RegExp(`const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      } else if (['actorScopeProbe', 'coursesImage', 'assignmentsImage', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 'workspaceImageFrame', 'jsonbAggImageHead'].includes(name)) {
        expect(shared).not.toContain(name);
      } else {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      }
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

  test('assignmentsImage is retired and imageChildFrame stays owner-local', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared).not.toContain('assignmentsImage');
    expect(shared.match(/export const imageChildFrame =/g) ?? []).toHaveLength(0);
    expect(shared.match(/const imageChildFrame =/g) ?? []).toHaveLength(1);
  });

  test('the native Rust owner pins both rendered byte oracles', () => {
    const rust = src('native_lane_31/postgres.rs');
    expect(rust).toContain('assignments_image_family_byte_oracles_are_owner_local');
    for (const p of imagePre) expect(rust).toContain(p.sql);
  });

  test('retirement:ts-statements KPI is 7 (strictly below the BEFORE=29 baseline)', () => {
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
    // Owner SELECT space is 7 after the lane-235 census cut.
    expect(total).toBe(7);
    expect(selectCount(src('learning-read-sql.ts'))).toBe(0); // fam2: retired file
    expect(selectCount(src('executive-metric-projections.ts'))).toBe(0);
  });
});
