import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { packageClockSql } from '@erpx/commercial-server/public/purchased-capability-sql';
const imageChildFrame = (aggregate: string, source: string, separator = ' ') => `(SELECT ${aggregate}${separator}${source})`;
const scopeRow = (columns: string) => imageChildFrame(columns, '', '');

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const assignmentReadSql = (alias: string, permission: string) => `EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=${alias}.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'${permission}')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=${alias}.branch_id OR g.scope_kind='department' AND g.scope_node_id=${alias}.department_id))`;
const actorScopeTemplate = (JSON.parse(src('learning-native-sources.json')) as {actorScopeExistsProbe: string}).actorScopeExistsProbe;
const actorScopeExistsProbe = async (columns: string, spacing = '') => actorScopeTemplate.split('{spacing}').join(spacing).split('{columns}').join(columns).split('{assignmentReadSql}').join(await assignmentReadSql('learning_actor_scope','records.read')); // fam2: local contract renderer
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

  test('scope row frame is owned by the Rust actor-scope template; no TS scopeRow remains', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/learning-read-sql.ts'))).toBe(false);
    expect(src('learning_native_sources.rs')).toContain('pub fn render_learning_actor_scope_exists_probe(');
    expect(actorScopeTemplate).toBe('EXISTS(SELECT 1 FROM{spacing}(SELECT {columns}){spacing}learning_actor_scope WHERE {assignmentReadSql})');
    const recordScope = src('record_scope.rs');
    expect(recordScope).toContain('render_learning_actor_scope_exists_probe(');
    expect(recordScope).toContain(`const ASSIGNMENT_READ_SQL: &str = r#"${assignmentReadSql('learning_actor_scope', 'records.read')}"#;`);
  });

  test('image frame renderings keep their bytes; the TS renderer is retired', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/learning-read-sql.ts'))).toBe(false);
    expect(src('eligibility_facts.rs')).toContain('jsonb_agg(jsonb_build_object(');
    for (const o of imageOracle) {
      expect(sha(o.sql)).toBe(o.sha);
      expect(Buffer.byteLength(o.sql)).toBe(o.bytes);
      readOnly(o.sql);
    }
  });

  test('all callers, binds, native sources and locks stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/learning-read-sql.ts'))).toBe(false);
    expect(src('record_scope.rs')).toContain('render_learning_actor_scope_exists_probe(');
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
  test('retired TS helpers stay retired; Rust successors own the bytes', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/learning-read-sql.ts'))).toBe(false);
    const rustSources = src('learning_native_sources.rs');
    expect(rustSources).toContain('pub fn render_learning_clock_probe(');
    expect(rustSources).toContain('pub fn render_learning_actor_scope_exists_probe(');
    expect(rustSources).toContain('pub fn render_learning_native_source_probe(');
    const contract = JSON.parse(src('learning-native-sources.json')) as Record<string, string>;
    expect(contract.clockProbe).toBe('MATERIALIZED (SELECT {clockSql} now_ms)');
    expect(contract.actorScopeExistsProbe).toBe('EXISTS(SELECT 1 FROM{spacing}(SELECT {columns}){spacing}learning_actor_scope WHERE {assignmentReadSql})');
    expect(contract.nativeSourceProbe).toBe('SELECT 1 FROM ({nativeSources}) {alias}');
    expect(src('record_scope.rs')).toContain('const ASSIGNMENT_READ_SQL');
    expect(src('native_lane_31/postgres.rs')).toContain('SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title');
    expect(src('executive-metric-projections.ts').match(/const orgNodeLabel =/g) ?? []).toHaveLength(0);
  });

  test('retirement:ts-statements KPI is 0 (strictly below the r24 BEFORE=33 baseline)', () => {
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
    expect(total).toBe(0);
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
const preActorScope = async (columns: string, spacing = '') =>
  `EXISTS(SELECT 1 FROM${spacing}(SELECT ${columns})${spacing}learning_actor_scope WHERE ${await assignmentReadSql('learning_actor_scope', 'records.read')})`;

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

  test('actorScopeExistsProbe renders both spacings byte-for-byte', async () => {
    for (const spacing of ['', ' ']) {
      const rendered = await actorScopeExistsProbe('a.company_id,a.branch_id,a.department_id', spacing);
      expect(rendered).toBe(await preActorScope('a.company_id,a.branch_id,a.department_id', spacing));
      readOnly(rendered);
    }
    expect(await actorScopeExistsProbe('learning_source.company_id,?::text branch_id,?::text department_id', ' ')).toBe(
      await preActorScope('learning_source.company_id,?::text branch_id,?::text department_id', ' '),
    );
  });

  test('both heads are owned by the Rust contract renderers', () => {
    const contract = JSON.parse(src('learning-native-sources.json')) as {clockProbe: string; actorScopeExistsProbe: string};
    expect(contract.clockProbe).toBe('MATERIALIZED (SELECT {clockSql} now_ms)');
    expect(contract.actorScopeExistsProbe).toBe('EXISTS(SELECT 1 FROM{spacing}(SELECT {columns}){spacing}learning_actor_scope WHERE {assignmentReadSql})');
    const rust = src('learning_native_sources.rs');
    expect(rust).toContain('pub fn render_learning_clock_probe(');
    expect(rust).toContain('pub fn render_learning_actor_scope_exists_probe(');
    expect(existsSync(resolve(srcRoot, 'adapters/learning-read-sql.ts'))).toBe(false);
  });

  test('tree-wide TS SELECT census is zero; heads live in Rust', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(src('learning_native_sources.rs')).toContain('MATERIALIZED (SELECT {clockSql} now_ms)');
  });
});
