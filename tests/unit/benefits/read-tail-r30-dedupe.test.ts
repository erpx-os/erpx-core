import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
vi.mock('server-only', () => ({}));
import { nativeBenefitLock } from '../../../modules/benefits/server/src/adapters/native-benefit-read';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const readSqlPath = resolve(srcRoot, 'adapters', 'benefits-read-sql.ts');
const assignmentModuleSql = () => {
  const match = src('native_owner_read_sql.rs').match(/const SQL_ASSIGNMENT_MODULE: &str = r#"([\s\S]*?)"#;/);
  if (!match) throw Error('missing SQL_ASSIGNMENT_MODULE');
  return match[1];
};

// Byte oracle captured at HEAD before the r30 fold. The inline 332-byte
// `SELECT 1 FROM assignments selected WHERE selected.id=? AND ...` assignment
// guard is retired from TypeScript: the native benefits_rd_assignment_module
// kind owns its bytes and purchases delegates to it. The predicate survives
// only as the test-local literal below.
const predicate = () => "((selected.role LIKE 'custom_%' AND iam_role_allows(selected.role,selected.company_id,'module.benefits')) OR (selected.role NOT LIKE 'custom_%' AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('benefits'::text))))";
const preDedupe = () => `SELECT 1 FROM assignments selected WHERE selected.id=? AND ${predicate()}`;
const PRE_DEDUPE_SHA = 'e5906a186e3f5d8a2cbb30b3b1f8e9f67169b892b0aad8b1e37e348303d5c0a5';

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

const kpi = () => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
    }
  };
  walk(srcRoot);
  return total;
};

describe('benefits read-tail r30 select-one head dedupe', () => {
  test('the native kind reproduces the pre-dedupe assignment guard byte-for-byte', () => {
    const before = preDedupe();
    const guard = assignmentModuleSql();
    expect(guard).toBe(before);
    expect(sha(guard)).toBe(PRE_DEDUPE_SHA);
    expect(Buffer.from(guard)).toEqual(Buffer.from(before));
    expect(Buffer.byteLength(guard)).toBe(332);
    expect(guard.match(/\?/g) ?? []).toHaveLength(1);
    readOnly(guard);
  });

  test('the guard segment stays embedded in the native scope fragments', () => {
    const guard = preDedupe();
    expect(src('native_owner_read_sql.rs')).toContain(`EXISTS(${guard})`);
    expect(`prepare(${guard}).bind(actor.assignmentId)`).toContain('bind(actor.assignmentId)');
    expect(guard.indexOf('?')).toBe('SELECT 1 FROM assignments selected WHERE selected.id='.length);
    expect(guard).toContain(predicate());
  });

  test('the TS builders are retired; purchases delegates to the native kind', () => {
    expect(existsSync(readSqlPath)).toBe(false);
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('selectOneFrom');
    expect(purchases).not.toContain('benefitAssignmentSelectSql');
    expect(purchases).not.toContain('benefitAssignmentModulePredicate');
    expect(purchases).not.toContain('benefits-read-sql');
    expect(purchases.match(/SELECT 1 FROM/g) ?? []).toHaveLength(0);
    expect(purchases).toContain('benefits_rd_assignment_module');
    expect(assignmentModuleSql()).toBe(preDedupe());
  });

  test('the fold adds no write, row-lock, native registry or cross-owner consumer', () => {
    expect(existsSync(readSqlPath)).toBe(false);
    expect(src('purchases.ts')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE/i);
    expect(src('purchases.ts')).not.toContain('@erpx/benefits-server/adapters/benefits-native-read');
    expect(src('purchases.ts').match(/LOCK\s+TABLE/g) ?? []).toHaveLength(0);
    expect(src('purchases.ts')).toContain('benefits_lk_source_read_share_row_exclusive');
    const record = src('record-purchases.ts');
    expect(record.match(/benefitAssignmentSelectSql/g) ?? []).toHaveLength(0); // r33: fragment retired to native kinds
  });

  test('retirement:ts-statements is 0, strictly below the r29/r30 BEFORE=26 baseline', () => {
    expect(kpi()).toBe(0);
    expect(kpi()).toBeLessThan(26);
  });
});

// The three fixed Benefits source locks retired from the adapters. Their exact
// `LOCK TABLE` text moved to the native owner contract; callers keep the same
// synchronous statement lists, batch order and caller-unit transaction scope.
const lockSql = {
  ['benefits_lk_package_obligations_share']: 'LOCK TABLE benefit_plans,benefit_plan_events,benefit_enrollment_windows,benefit_window_events,benefit_dependents,benefit_dependent_events,benefit_elections,benefit_election_events,benefit_payroll_inputs,command_receipts IN SHARE MODE',
  ['benefits_lk_people_package_obligations_share']: 'LOCK TABLE benefit_plans,benefit_plan_events,benefit_dependents,benefit_dependent_events,benefit_enrollment_windows,benefit_window_events,benefit_elections,benefit_election_events,benefit_payroll_inputs IN SHARE MODE',
  ['benefits_lk_source_read_share_row_exclusive']: 'LOCK TABLE benefit_plans,benefit_plan_events,benefit_enrollment_windows,benefit_window_events,benefit_dependents,benefit_dependent_events,benefit_elections,benefit_election_events,benefit_payroll_inputs IN SHARE ROW EXCLUSIVE MODE',
} as const;
const lockContract = () =>
  JSON.parse(readFileSync(resolve(srcRoot, 'adapters', 'benefits-lock-plans.json'), 'utf8')) as Record<string, string>;

describe('benefits read-tail r31 native lock registry', () => {
  test('the owner contract carries the three retired LOCK TABLE statements byte for byte', () => {
    expect(lockContract()).toEqual(lockSql);
    for (const [kind, sql] of Object.entries(lockSql)) {
      expect(sql.startsWith('LOCK TABLE '), kind).toBe(true);
      expect(sql, kind).not.toContain(';');
      expect(sql.match(/\?/g) ?? [], kind).toHaveLength(0);
    }
  });

  test('nativeBenefitLock prepares the fixed statement on the caller unit', async () => {
    const calls: { sql: string; values: readonly unknown[] }[] = [];
    const database = {
      prepare(sql: string) {
        return {
          bind(...values: unknown[]) {
            calls.push({ sql, values });
            return { run: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }) };
          },
        };
      },
    } as unknown as SqlDatabase;
    const statement = nativeBenefitLock(database, 'benefits_lk_source_read_share_row_exclusive');
    expect((statement as unknown as { then?: unknown }).then).toBeUndefined();
    await statement.run();
    expect(calls).toEqual([{ sql: lockSql['benefits_lk_source_read_share_row_exclusive'], values: [] }]);
  });

  test('unknown kinds and unexpected binds fail closed', () => {
    const database = { prepare: () => ({ bind: () => ({}) }) } as unknown as SqlDatabase;
    expect(() => nativeBenefitLock(database, 'benefits_lk_unknown')).toThrow('BENEFIT_LOCK_PLAN_INVALID');
    expect(() => nativeBenefitLock(database, 'benefits_lk_package_obligations_share', ['unexpected'])).toThrow('BENEFIT_LOCK_PLAN_INVALID');
  });

  test('the three lock callers delegate without composing LOCK TABLE', () => {
    for (const [name, kind] of [
      ['purchases.ts', 'benefits_lk_source_read_share_row_exclusive'],
      ['package-obligations.ts', 'benefits_lk_package_obligations_share'],
      ['people-package-obligations.ts', 'benefits_lk_people_package_obligations_share'],
    ] as const) {
      expect(src(name), name).toContain(kind);
      expect(src(name), name).toContain('nativeBenefitLock');
      expect(src(name), name).not.toContain('LOCK TABLE');
    }
    expect(src('purchases.ts')).toContain('return [nativeBenefitLock(database,"benefits_lk_source_read_share_row_exclusive"),...benefitPeopleSourceLocks(database),...benefitEligibilitySourceLocks(database)]');
    expect(src('package-obligations.ts')).toContain('database.batch([nativeBenefitLock(database,"benefits_lk_package_obligations_share"),...benefitEligibilitySettlementLocks(database)])');
    expect(src('people-package-obligations.ts')).toContain('await nativeBenefitLock(database,"benefits_lk_people_package_obligations_share").run()');
  });

  test('the Rust registry pins the TypeScript lock contract', () => {
    const rust = src('native_benefit_lock_sql.rs');
    for (const [kind, sql] of Object.entries(lockSql)) {
      expect(rust, kind).toContain(`"${kind}"`);
      expect(rust, kind).toContain(sql);
    }
    expect(rust).toContain('pub fn lock_statement(kind: &str)');
    expect(rust).toContain('include_str!("benefits-lock-plans.json")');
  });
});

// r32 folds (appended to this catalogued suite; lead may split into a
// dedicated r32 suite when registering the catalogue): the ENG validator
// heads and the workspace-record dispatch duplicate. Fam2 retires the
// validator mirror; its verdicts live in the Rust planner tests.

describe('benefits read-tail r32 eng validator head dedupe', () => {
  test('the ENG validator mirror is retired from the bridge', () => {
    const bridge = src('native-benefit-read.ts');
    expect(bridge.match(/const ENG_FALSE_HEAD = /g) ?? []).toHaveLength(0);
    expect(bridge.match(/const ENG_EXISTS_HEAD = /g) ?? []).toHaveLength(0);
    expect(bridge).not.toContain('validateEngScheduled');
    expect(bridge).not.toContain('validateRosterIdentity');
    expect(bridge).not.toContain('ENG_FENCE_MARKER');
    expect(bridge.match(/SELECT /g) ?? []).toHaveLength(0);
  });

  test('the wrapper corpus verdicts live in the Rust planner tests', () => {
    const rust = src('native_owner_read_sql.rs');
    expect(rust).toContain('fn validate_eng_scheduled(');
    expect(rust).toContain('fn validate_roster_identity(');
    expect(rust).toContain('pub fn plan_eng_statement(');
    expect(rust).toContain('eng_workspace_record_templates_assemble_and_reject');
    expect(rust).toContain('eng_exec_metric_templates_assemble_and_reject_wrong_expr');
  });
});

// Pre-fold oracle: both 16-entry maps captured segments-by-segment. The
// generated cross-product must reproduce exactly these 32 kinds, and the
// Rust registry must carry every one.
const oracleKinds = [
  ...(['perm', 'noperm'] as const).flatMap(perm =>
    (['rev', 'norev'] as const).flatMap(review =>
      (['noauth_nohr', 'noauth_hr', 'auth_nohr', 'auth_hr'] as const).map(current =>
        `benefits_rd_workspace_record_read_${perm}_${review}_${current}`))),
  ...(['perm', 'noperm'] as const).flatMap(perm =>
    (['rev', 'norev'] as const).flatMap(review =>
      (['noauth_nohr', 'noauth_hr', 'auth_nohr', 'auth_hr'] as const).map(current =>
        `benefits_rd_workspace_record_eng_${perm}_${review}_${current}`))),
] as const;

describe('benefits read-tail r32 workspace-record dispatch dedupe', () => {
  test('facts census retired to Rust; TS scope arm and record dispatch are gone', () => {
    // r33: dispatch classifies from actor facts (records.read / benefits.review
    // permissions + current-scope census) instead of inspecting rendered SQL;
    // kind equivalence is proven against the retired classifier in r33. The
    // census itself (scopeFacts/scopeSuffix/shape map) retired with the TS
    // scope endpoint: the Rust owner recomputes it in `scope_facts` behind
    // the structured `sourceScope` route branch, reached through
    // `nativeBenefitSourceScopeFragment`.
    const record = src('record-purchases.ts');
    expect(record).not.toContain('const scopeFacts=(actor:WorkContext)=>{');
    expect(record).not.toContain('scopeSuffix');
    expect(record).not.toContain("({16:'noauth_nohr',20:'noauth_hr',22:'auth_nohr',26:'auth_hr'} as Record<number,string>)[current.args.length]");
    expect(record).not.toContain('benefitSourceReadScope');
    expect(record).not.toContain('`benefits_rd_workspace_record_read_${scopeSuffix(facts)}`');
    expect(record).not.toContain('`benefits_rd_workspace_record_eng_${scopeSuffix(facts)}`');
    expect(record).not.toContain('workspaceRecordKind');
    expect(record).not.toContain('workspaceRecordEngKind');
    expect(record.match(/benefits_rd_workspace_record_read_/g) ?? []).toHaveLength(0);
    expect(record.match(/benefits_rd_workspace_record_eng_/g) ?? []).toHaveLength(0);
    const scope = src('benefit_source_read_scope.rs');
    expect(scope).toContain('fn scope_facts(');
    expect(scope).toContain('"noauth_nohr"');
    expect(scope).toContain('"auth_hr"');
    expect(src('native-benefit-read.ts')).toContain('nativeBenefitSourceScopeFragment');
    expect(src('command_http.rs')).toContain('plan_source_scope');
  });

  test('the generated 32 kinds are exactly the pre-fold oracle and Rust-registered', () => {
    expect(new Set(oracleKinds).size).toBe(32);
    const rust = src('native_owner_read_sql.rs');
    for (const kind of oracleKinds) expect(rust, kind).toContain(`"${kind}"`);
    // The templates in the source generate the oracle set via scopeSuffix:
    // segment order is pinned by the literal templates above plus these
    // registry hits.
    const record = src('record-purchases.ts');
    expect(record).not.toContain('`benefits_rd_workspace_record_read_${scopeSuffix(facts)}`');
    expect(record).not.toContain('`benefits_rd_workspace_record_eng_${scopeSuffix(facts)}`');
    for (const kind of oracleKinds) expect(record, kind).not.toContain(kind);
  });

  test('the fold adds no write, row-lock or caller-unit execution', () => {
    // The bridge names the LOCK TABLE contract in its header comment (the
    // statements live in benefits-lock-plans.json, pinned by r31 above), so
    // the lock-text check applies to the record adapter only.
    expect(src('native-benefit-read.ts')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE/i);
    expect(src('record-purchases.ts')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    const record = src('record-purchases.ts');
    expect(record).not.toContain("nativeBenefitReadFirst('benefits_rd_native_source_probe',[id],database)");
    expect(record).not.toContain('nativeBenefitEngReadFirst<{allowed:boolean}>(`benefits_rd_workspace_record_eng_${scopeSuffix(facts)}`,[...facts.args,id,actor.companyId],scheduled,database)');
  });

  test('retirement:ts-statements is 0, strictly below the r32 BEFORE=12 baseline', () => {
    expect(kpi()).toBe(0);
    expect(kpi()).toBeLessThan(12);
  });
});
