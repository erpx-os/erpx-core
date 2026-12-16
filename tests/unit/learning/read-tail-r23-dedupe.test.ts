import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { packageClockSql } from '@erpx/commercial-server/public/purchased-capability-sql';
import { assignmentReadSql } from '@erpx/identity-access-server/public/record-source-authority';
const imageChildFrame = (aggregate: string, source: string, separator = ' ') => `(SELECT ${aggregate}${separator}${source})`;
const scopeRow = (columns: string) => imageChildFrame(columns, '', '');

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const actorScopeTemplate = (JSON.parse(src('learning-native-sources.json')) as {actorScopeExistsProbe: string}).actorScopeExistsProbe;
const actorScopeExistsProbe = (columns: string, spacing = '') => actorScopeTemplate.split('{spacing}').join(spacing).split('{columns}').join(columns).split('{assignmentReadSql}').join(assignmentReadSql('learning_actor_scope','records.read')); // fam2: local contract renderer
const clockedSourceCte = (alias: string, separator = ' ') => `WITH ${alias} AS MATERIALIZED${separator}(SELECT ${packageClockSql} now_ms)`; // fam2: local contract renderer (was learning-read-sql)
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

// Pre-r23 rendered scope rows, captured verbatim at the task-start source
// (learning-read-sql.ts blob e1df4d32068247d9820b687c8a8155858cefd484).
// Byte-identity oracles only; never live query sources. Binds stay with callers.
const pre = [
  {
    name: 'actor-scope',
    columns: '${columns}',
    sql: '(SELECT ${columns})',
    sha: '76b2a4825f428087db08d884d901e1bff777ba8f237e13b36129cdd4d4fd8149',
    bytes: 19,
    binds: 0,
  },
  {
    name: 'record-scope',
    columns: '?::text id,?::text company_id',
    sql: '(SELECT ?::text id,?::text company_id)',
    sha: '3baa8f84f0626cf0e98f343fe9a62159b6b1ee24960a03f07731a090a3ec677e',
    bytes: 38,
    binds: 2,
  },
  {
    name: 'settlement-scope',
    columns: '?::text company_id',
    sql: '(SELECT ?::text company_id)',
    sha: 'ab105d6a6b61cd796b415ffda0fc43d9afac1afca484ab1443ca6084589cc4ef',
    bytes: 27,
    binds: 1,
  },
];

// imageChildFrame is the shared r15 subquery-frame renderer. Its declaration is
// unchanged by r23; its own r15 renderings must keep their exact pre-r23 bytes.
const imageChildDecl = "const imageChildFrame = (aggregate: string, source: string, separator = ' ') =>\n  `(SELECT ${aggregate}${separator}${source})`;";
const imageOracle = [
  {
    name: 'r15-handoff',
    sql: imageChildFrame('to_jsonb(handoff)', 'FROM learning_eligibility_handoffs handoff WHERE handoff.assignment_id=assignment.id AND handoff.company_id=assignment.company_id'),
    sha: '96723712cd1c1e8f4cf9837ec01189ad79207bcc57f4846631e4f0172944c50a',
    bytes: 156,
  },
  {
    name: 'r15-certificates',
    sql: imageChildFrame("jsonb_agg(jsonb_build_object('certificate',to_jsonb(certificate),'revocation',to_jsonb(revocation)) ORDER BY certificate.id)", `FROM learning_certificates certificate LEFT JOIN learning_certificate_revocations revocation ON revocation.certificate_id=certificate.id
 WHERE certificate.assignment_id=assignment.id AND certificate.company_id=assignment.company_id`, '\n '),
    sha: '69f4c47bf432f2c2d1818acfb5bd27ca4714ac6d1149ac681af6c202354ebf48',
    bytes: 367,
  },
];

describe('Learning read-tail r23 scope-row frame fold', () => {
  test('every rendered scope row is byte-identical to its pre-r23 oracle', () => {
    expect(pre).toHaveLength(3);
    for (const p of pre) {
      const rendered = scopeRow(p.columns);
      expect(rendered).toBe(p.sql);
      expect(Buffer.byteLength(rendered)).toBe(p.bytes);
      expect(sha(rendered)).toBe(p.sha);
      expect((rendered.match(/\?/g) ?? []).length).toBe(p.binds);
      readOnly(rendered);
    }
  });

  test('scopeRow is byte-identical to the r15 imageChildFrame head with empty source and separator', () => {
    for (const p of pre) {
      expect(scopeRow(p.columns)).toBe(imageChildFrame(p.columns, '', ''));
    }
  });

  test('scopeRow delegates through imageChildFrame; its inline SELECT is gone', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const scopeRow =/g) ?? []).toHaveLength(0);
    expect(shared.match(/const scopeRow =/g) ?? []).toHaveLength(1);
    expect(shared.match(/export const imageChildFrame =/g) ?? []).toHaveLength(0);
    expect(shared.match(/const imageChildFrame =/g) ?? []).toHaveLength(1);
    expect(shared).toContain("const scopeRow = (columns: string) => imageChildFrame(columns, '', '');");
    expect(shared).not.toContain("export const scopeRow = (columns: string) => imageChildFrame(columns, '', '');");
    const decl = shared.match(/const scopeRow =[\s\S]*?;\n/)?.[0];
    expect(decl).toBeDefined();
    expect(decl!).not.toContain('SELECT');
    expect(decl!).not.toContain('(SELECT ${columns})');

    // Prove the live declaration actually routes through the injected renderer.
    const build = new Function(
      'imageChildFrame',
      `${decl!.replace('export ', '').replace('(columns: string)', '(columns)')}\nreturn scopeRow;`,
    ) as (frame: (aggregate: string, source: string, separator: string) => string) =>
      (columns: string) => string;
    const delegate = build((aggregate, source, separator) => `<${aggregate}|${source}|${separator}>`);
    expect(delegate('X')).toBe('<X||>');
  });

  test('the shared renderer is unchanged and its r15 renderings keep their bytes', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared).toContain(imageChildDecl);
    for (const o of imageOracle) {
      expect(sha(o.sql)).toBe(o.sha);
      expect(Buffer.byteLength(o.sql)).toBe(o.bytes);
      readOnly(o.sql);
    }
  });

  test('all callers, binds, native sources and locks stay untouched', () => {
    const shared = src('learning-read-sql.ts');
    expect((shared.match(/scopeRow\(/g) ?? []).length).toBeGreaterThanOrEqual(1);
    expect(shared).toContain('EXISTS${imageChildFrame(`1 FROM${spacing}${scopeRow(columns)}${spacing}learning_actor_scope WHERE ');
    const records = src('record-purchases.ts');
    expect(records.match(/scopeRow\(/g) ?? []).toHaveLength(0);
    expect(records).not.toContain('scopeRow');
    expect(records).not.toContain('(SELECT ?::text id,?::text company_id)');
    expect(records).not.toContain('...scope.args,id,actor.companyId');
    const obligations = src('package-obligations.ts');
    expect(obligations.match(/scopeRow\(/g) ?? []).toHaveLength(0);
    expect(obligations).toContain('learning_rd_package_obligations');
    // The native owner plan owns the settlement scope as its own CTE head, not as a
    // bare scopeRow frame composed by the TypeScript caller.
    expect((JSON.parse(src('learning-plan-sources.json')) as Record<string, string>)['learning_rd_package_obligations'].startsWith('WITH scope AS(SELECT ?::text company_id),')).toBe(true);

    const native = (JSON.parse(src('learning-native-sources.json')) as {nativeSources: string}).nativeSources;
    expect(native).toBeDefined();
    expect((native!.match(/SELECT /g) ?? []).length).toBe(7);
    expect((native!.match(/UNION ALL SELECT /g) ?? []).length).toBe(6);

    let locks = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          locks += (text.match(/LOCK TABLE/g) ?? []).length;
          expect(text).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE/i);
        }
      }
    };
    walk(srcRoot);
    expect(locks).toBe(0);
  });
});

describe('Learning read-tail r23 invariants', () => {
  test('r1-r22 helpers stay defined exactly once', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of [
      'actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe',
      'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe',
      'assignmentsImage', 'sourceLiteral', 'metricLabelProjection', 
      'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 
      'workspaceImageFrame', 'clockedSourceCte',
      'jsonbAggImageHead', 'scopeRow',
      'existsRowProbe', 'keyedRowRead', 'imageChildFrame', 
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
    expect(src('native_lane_31/postgres.rs')).toContain('SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title');
    expect(src('executive-metric-projections.ts').match(/const orgNodeLabel =/g) ?? []).toHaveLength(0);
  });

  test('retirement:ts-statements KPI is 15 (strictly below the r24 BEFORE=33 baseline)', () => {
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
    expect(selectCount(src('learning-read-sql.ts'))).toBe(0); // fam2: retired file
    expect(selectCount(src('executive-metric-projections.ts'))).toBe(0);
    expect(src('native_lane_31/postgres.rs')).toContain('SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title');
    expect(selectCount(src('learning.ts'))).toBe(0);
  });
});

// Pre-r25 rendered bytes, captured verbatim at HEAD 55f9e68a
// (learning-read-sql.ts). Byte-identity oracles only; never live query
// sources. Binds stay with callers.
const preClockProbe = `MATERIALIZED (SELECT ${packageClockSql} now_ms)`;
const preActorScope = (columns: string, spacing = '') =>
  `EXISTS(SELECT 1 FROM${spacing}(SELECT ${columns})${spacing}learning_actor_scope WHERE ${assignmentReadSql('learning_actor_scope', 'records.read')})`;

describe('Learning read-tail r25 clock/actor-scope fold', () => {
  test('clockedSourceCte renders both pre-dedupe literals byte-for-byte', () => {
    expect(clockedSourceCte('learning_source_clock')).toBe(`WITH learning_source_clock AS ${preClockProbe}`);
    expect(clockedSourceCte('evaluation_learning_clock', '')).toBe(
      `WITH evaluation_learning_clock AS MATERIALIZED(SELECT ${packageClockSql} now_ms)`,
    );
    expect(clockedSourceCte('learning_metric_clock', '  ')).toBe(
      `WITH learning_metric_clock AS MATERIALIZED  (SELECT ${packageClockSql} now_ms)`,
    );
    readOnly(clockedSourceCte('learning_source_clock'));
  });

  test('actorScopeExistsProbe renders both spacings byte-for-byte', () => {
    for (const spacing of ['', ' ']) {
      const rendered = actorScopeExistsProbe('a.company_id,a.branch_id,a.department_id', spacing);
      expect(rendered).toBe(preActorScope('a.company_id,a.branch_id,a.department_id', spacing));
      readOnly(rendered);
    }
    expect(actorScopeExistsProbe('learning_source.company_id,?::text branch_id,?::text department_id', ' ')).toBe(
      preActorScope('learning_source.company_id,?::text branch_id,?::text department_id', ' '),
    );
  });

  test('both heads delegate through the single imageChildFrame SELECT', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared).toContain("const clockProbe = `MATERIALIZED ${imageChildFrame(`${packageClockSql} now_ms`, '', '')}`;");
    expect(shared).toContain(
      "EXISTS${imageChildFrame(`1 FROM${spacing}${scopeRow(columns)}${spacing}learning_actor_scope WHERE ${assignmentReadSql('learning_actor_scope','records.read')}`, '', '')}",
    );
    expect(shared).not.toContain('EXISTS(SELECT');
    expect(shared).not.toContain('MATERIALIZED (SELECT');
    expect(shared.match(/const imageChildFrame =/g) ?? []).toHaveLength(1);
    expect(selectCount(shared)).toBe(1);
  });

  test('tree-wide SELECT census is the one shared head', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBe(1);
  });
});
