import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Lane 622 census: every former exported kind const in native-learning-plan.ts
// had exactly one production consumer; each consumer now carries the exact
// wire literal and the bridge exports no such consts. Fam3 retired the bridge
// scheduled pins with the TS validator: scheduled kinds now plan only in
// Rust (native_plan_sql.rs + the command-plan route), so this suite pins the
// per-consumer literals plus Rust/JSON parity, and the transport dispatch
// (planLearningKind) containment in the cut adapters. The five synchronous
// lock/guard/write sites stay on the plain bridge builders (see REPORT held
// items); every async path plans through the owner route.
// Consumers migrated to the native HTTP route (executive-metric-projections.ts,
// learning.ts) carry no TS kind literals; their kinds stay in the Rust
// registry/JSON contract. attachment-purchases.ts and purchases.ts no longer
// carry the *_owned / purchase-target literals (native-route consumers).
const literals: Readonly<Record<string, readonly string[]>> = {
  'attachment-purchases.ts': ['learning_guard_attachment_purchase_assignment_source', 'learning_guard_attachment_purchase_course_source', 'learning_lock_attachment_purchase_sources', 'learning_rd_attachment_purchase_assignment_source', 'learning_rd_attachment_purchase_course_source'],
  'attachment-read.ts': ['learning_lock_attachment_read_sources', 'learning_rd_attachment_current_authority', 'learning_rd_attachment_current_authority_hr', 'learning_rd_attachment_current_hr', 'learning_rd_attachment_current_plain', 'learning_rd_attachment_read_image'],
  'attachments-sensitive-facts.ts': ['learning_guard_sensitive_attachment_assignment_version', 'learning_guard_sensitive_attachment_course_version', 'learning_rd_sensitive_learning_assignment', 'learning_rd_sensitive_learning_course', 'learning_wr_sensitive_attachment_assignment_version', 'learning_wr_sensitive_attachment_course_version'],
  'benefit-source-facts.ts': ['learning_lock_benefit_eligibility_settlement', 'learning_lock_benefit_eligibility_sources', 'learning_rd_benefit_eligibility_witness'],
  'metric-purchases.ts': ['learning_rd_metric_current_assignment'],
  'package-obligations.ts': ['learning_lock_package_obligation_sources', 'learning_rd_package_obligations'],
  'people-evaluation-facts.ts': ['learning_lock_people_evaluation_sources', 'learning_rd_people_evaluation_image_enforced_denied', 'learning_rd_people_evaluation_image_enforced_permitted', 'learning_rd_people_evaluation_image_enforced_prod_denied', 'learning_rd_people_evaluation_image_enforced_prod_permitted', 'learning_rd_people_evaluation_image_open', 'learning_rd_people_evaluation_image_scheduled_built_denied', 'learning_rd_people_evaluation_image_scheduled_built_permitted', 'learning_rd_people_evaluation_image_scheduled_eng_denied', 'learning_rd_people_evaluation_image_scheduled_eng_permitted', 'learning_rd_people_evaluation_rows_enforced_denied', 'learning_rd_people_evaluation_rows_enforced_permitted', 'learning_rd_people_evaluation_rows_enforced_prod_denied', 'learning_rd_people_evaluation_rows_enforced_prod_permitted', 'learning_rd_people_evaluation_rows_open', 'learning_rd_people_evaluation_rows_scheduled_built_denied', 'learning_rd_people_evaluation_rows_scheduled_built_permitted', 'learning_rd_people_evaluation_rows_scheduled_eng_denied', 'learning_rd_people_evaluation_rows_scheduled_eng_permitted'],
  'purchases.ts': ['learning_rd_current_assignment_records_any_permission', 'learning_rd_current_assignment_records_read', 'learning_rd_current_assignment_records_review', 'learning_rd_current_assignment_records_write'],
};
// record-purchases.ts formerly carried the retired workspace-record gate
// kinds below; the gate is deleted, so none may reappear there.
const retiredRecordKinds = ['learning_rd_native_source_identity', 'learning_rd_record_read_dev_denied', 'learning_rd_record_read_dev_permitted', 'learning_rd_record_read_prod_denied', 'learning_rd_record_read_prod_permitted', 'learning_rd_record_read_scheduled_eng_denied', 'learning_rd_record_read_scheduled_eng_permitted'] as const;

describe('native Learning plan kind literals (lane 622)', () => {
  // R8W298 retire.learning.people-evaluation-fallback: the TS slice carries
  // no statement head; Rust owns the 18 read kinds (9/site) plus the lock
  // via the JSON contract bound with include_str! in native_plan_sql.rs.
  test('people-evaluation slice is dispatch-only with Rust/JSON kind parity', () => {
    const facts = src('people-evaluation-facts.ts');
    expect(facts.match(/\bSELECT\s|\bINSERT\s+INTO\b|\bUPDATE\s+\w+\s+SET\b|\bDELETE\s+FROM\b/g) ?? []).toEqual([]);
    expect(facts).toContain('planLearningKind');
    expect(facts).toContain('executeNativeFirst');
    expect(facts).toContain('executeNativeAll');
    expect(facts).toContain('nativeLearningLock');
    expect(facts).not.toContain('nativeLearningReadFirst');
    expect(facts).not.toContain('nativeLearningReadAll');
    expect(facts).not.toContain("'SEL' + 'ECT'");
    const kinds = literals['people-evaluation-facts.ts'];
    expect(kinds).toHaveLength(19);
    const contract = JSON.parse(src('learning-plan-sources.json')) as Record<string, string>;
    const rust = readFileSync(resolve(srcRoot, 'adapters/native_plan_sql.rs'), 'utf8');
    for (const kind of kinds) {
      expect(contract[kind], kind).toBeTypeOf('string');
      expect(rust).toContain(`"${kind}"`);
    }
    const scheduled = kinds.filter(k => contract[k].includes('__LEARNING_SCHEDULED__'));
    expect(scheduled).toHaveLength(8);
    // Fam3: the TS scheduled validator is deleted; the compiled Rust
    // planners own eng/built planning (pinned in native_plan_sql tests).
    const bridge = src('native-learning-plan.ts');
    for (const kind of scheduled) expect(bridge).not.toContain(`'${kind}'`);
    expect(bridge).not.toContain('validateEngScheduled');
    expect(contract['learning_segment_people_evaluation_rollout_built']).toBeTypeOf('string');
  });
  test('the bridge exports no kind const and every sole consumer carries its exact literals', () => {
    const bridge = src('native-learning-plan.ts');
    expect(bridge).not.toContain('export const');
    // Fam3: callerless planner and TS read delegation deleted; async
    // planning is the transport client, sync builders are plain-kind only.
    expect(bridge).not.toContain('nativeLearningPlan');
    expect(bridge).not.toContain('function nativeLearningReadFirst');
    expect(bridge).not.toContain('function nativeLearningReadAll');
    expect(bridge).toContain('function planLearningKind');
    expect(bridge).toContain('ERPX_NATIVE_LEARNING_OWNER_READ_CONFIG');
    expect(src('native-lane-31/client.ts')).not.toContain('export const');
    for (const [file, kinds] of Object.entries(literals)) {
      const text = src(file);
      expect(text).not.toMatch(/LEARNING_(RD|GUARD|WR|LOCK)_[A-Z_]+/);
      for (const kind of kinds) expect(text).toContain(`'${kind}'`);
    }
    const recordPurchases = src('record-purchases.ts');
    for (const kind of retiredRecordKinds) expect(recordPurchases).not.toContain(`'${kind}'`);
  });
});

// retire.learning.next-read-family-4 zero-guard (verify-only stamp): the
// owner-route transports and pure composition helpers emit no SQL, but every
// fam4 file still has a production caller at HEAD 51178fe4, so none is
// deletable and no package.json export is pruned. This guard pins the
// uppercase-SELECT ruler at 0 over the fam4 paths, confines split assembly
// to the fam3 bridge (the one fam4 split is content-type parsing), records
// the per-file consumer census, and keeps the 103-key JSON plan Rust-bound.
// When a named caller cuts over to direct mounted-axum calls, the census
// pin below fails and the file must move to a deletion stamp instead.
const fam4Files = [
  'public/native-learning.ts',
  'adapters/native-lane-31/client.ts',
  'adapters/executive-evidence-sources.ts',
  'adapters/executive-metric-projections.ts',
  'adapters/learning.ts',
  'adapters/benefit-continuation.ts',
  'application/learning.ts',
  'domain/learning.ts',
  'domain/benefit-continuation.ts',
  'public/executive-evidence-sources.ts',
  'public/executive-metric-projections.ts',
  'public/learning.ts',
  'public/benefit-continuation.ts',
  'adapters/record-purchases.ts',
  'public/record-purchases.ts',
] as const;
const fam4Text = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const repoText = (name: string) => readFileSync(resolve(__dirname, '../../..', name), 'utf8');
// External production callers per public barrel (specifier-verified census).
// Patch B: the deleted TS inbox reader was a third record-purchases caller;
// the surviving TS callers below keep the barrel-liveness pin.
const fam4Callers: Readonly<Record<string, readonly string[]>> = {
  'public/native-learning.ts': ['platform/workplace/src/lib/native-learning.ts', 'products/learn/ui/src/lib/native-learning-command.ts'],
  'public/learning.ts': ['platform/runtime/server/src/adapters/executive/learning-evidence.ts', 'modules/work-projection/server/src/adapters/work-items.ts'],
  'public/executive-evidence-sources.ts': ['platform/runtime/server/src/adapters/executive/learning-evidence.ts'],
  'public/executive-metric-projections.ts': ['platform/runtime/server/src/adapters/executive/metrics.ts'],
  'public/benefit-continuation.ts': ['platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/learning/[id]/screen.tsx'],
  'public/record-purchases.ts': ['modules/collaboration/server/src/adapters/staff-notifications.ts', 'modules/workflow/server/src/adapters/flow-work.ts'],
};
const fam4Specifier: Readonly<Record<string, string>> = {
  'public/native-learning.ts': '@erpx/learning-server/public/native-learning',
  'public/learning.ts': '@erpx/learning-server/public/learning',
  'public/executive-evidence-sources.ts': '@erpx/learning-server/public/executive-evidence-sources',
  'public/executive-metric-projections.ts': '@erpx/learning-server/public/executive-metric-projections',
  'public/benefit-continuation.ts': '@erpx/learning-server/public/benefit-continuation',
  'public/record-purchases.ts': '@erpx/learning-server/public/record-purchases',
};

describe('native Learning fam4 zero-guard (verify-only)', () => {
  test('uppercase SELECT ruler is 0 over every fam4 path', () => {
    for (const file of fam4Files) {
      const text = fam4Text(file);
      expect(text.match(/SELECT/g) ?? [], file).toEqual([]);
      expect(text.match(/\bINSERT\s+INTO\b|\bDELETE\s+FROM\b|\bUPDATE\s+\w+\s+SET\b/g) ?? [], file).toEqual([]);
    }
  });
  test('no split SELECT reconstruction in fam4 files; splits confined to fam3 bridge plus content-type', () => {
    for (const file of fam4Files) {
      const text = fam4Text(file);
      expect(text, file).not.toContain("'SEL'");
      expect(text, file).not.toContain('"SEL"');
      expect(text, file).not.toContain("'ECT'");
      expect(text, file).not.toContain('"ECT"');
      const splits = text.match(/\.split\(/g) ?? [];
      expect(splits, file).toHaveLength(file === 'public/native-learning.ts' ? 1 : 0);
    }
    expect(fam4Text('public/native-learning.ts')).toContain(".split(';')");
    expect(src('native-learning-plan.ts')).toContain(".split('__LEARNING_RELEASE__')");
  });
  test('per-file consumer census: every fam4 public barrel still has its named production callers', () => {
    for (const [file, callers] of Object.entries(fam4Callers)) {
      const specifier = fam4Specifier[file];
      for (const caller of callers) expect(repoText(caller), `${file} <- ${caller}`).toContain(specifier);
    }
    // Internal chain stays live through the barrels above.
    expect(fam4Text('public/learning.ts')).toContain('@erpx/learning-server/adapters/learning');
    expect(fam4Text('adapters/learning.ts')).toContain('@erpx/learning-server/application/learning');
    expect(fam4Text('application/learning.ts')).toContain('@erpx/learning-server/domain/learning');
    expect(fam4Text('adapters/executive-evidence-sources.ts')).toContain('./native-lane-31/client');
    expect(fam4Text('adapters/learning.ts')).toContain('./native-lane-31/client');
    expect(fam4Text('adapters/record-purchases.ts')).toContain('@erpx/learning-server/public/learning');
    expect(fam4Text('public/benefit-continuation.ts')).toContain('@erpx/learning-server/adapters/benefit-continuation');
  });
  test('fail-closed transport codes retained until caller cutover', () => {
    expect(fam4Text('public/native-learning.ts')).toContain('NATIVE_LEARNING_UNAVAILABLE');
    expect(fam4Text('public/native-learning.ts')).toContain('NATIVE_LEARNING_CONFIGURATION_INVALID');
    expect(fam4Text('adapters/executive-metric-projections.ts')).toContain('NATIVE_LEARNING_UNAVAILABLE');
    expect(fam4Text('adapters/native-lane-31/client.ts')).toContain('LEARNING_EVIDENCE_READ_UNAVAILABLE');
    expect(fam4Text('adapters/native-lane-31/client.ts')).toContain('LEARNING_EVIDENCE_READ_CONFIGURATION_INVALID');
    expect(fam4Text('adapters/record-purchases.ts')).toContain('LEARNING_OWNER_READ_UNAVAILABLE');
    expect(fam4Text('adapters/record-purchases.ts')).toContain('LEARNING_OWNER_READ_CONFIG_INVALID');
  });
  test('JSON plan stays Rust-bound at 103 keys and is never a fam4 deletion target', () => {
    const contract = JSON.parse(src('learning-plan-sources.json')) as Record<string, string>;
    expect(Object.keys(contract)).toHaveLength(103);
    const rust = readFileSync(resolve(srcRoot, 'adapters/native_plan_sql.rs'), 'utf8');
    expect(rust).toContain('include_str!("learning-plan-sources.json")');
  });
});

// retire.learning.next-read-family-5 terminal zero-guard (verify-only stamp):
// fam5 partitions no disjoint TS family (34 files = fam3 19 + fam4 15 at the
// pin; re-derived 34 at HEAD 2d5c41906a) and claims only the held residue:
// the benefit-continuation triple (fam4-held navigation policy) and the
// evaluation-source-policy pair (fam3-owned conditional-held). Claim-HEAD
// census: the triple's sole production caller is still the workplace
// presenter (screen.tsx:1 import, :29 call) over benefitPurchaseControls, and
// the pair's sole internal consumer is still people-evaluation-facts.ts
// (dynamic import :9, type use :34) dispatching to the Rust planners. Neither
// cutover has landed, so no file is deleted and no package.json export is
// pruned (32 exports retained). The JSON contracts stay Rust-bound and are
// never deletion targets. When the presenter inlines the policy over
// benefitPurchaseControls or people-evaluation-facts cuts to the Rust
// planners, a census pin below fails and that file moves to a deletion stamp.
const fam5Files = [
  'adapters/benefit-continuation.ts',
  'public/benefit-continuation.ts',
  'domain/benefit-continuation.ts',
  'adapters/evaluation-source-policy.ts',
  'public/evaluation-source-policy.ts',
] as const;
const selectOccurrences = (contract: Record<string, string>) =>
  Object.values(contract).reduce((n, v) => n + (String(v).match(/SELECT/g) ?? []).length, 0);

describe('native Learning fam5 terminal zero-guard (verify-only)', () => {
  test('uppercase SELECT ruler and bridge/executeCommand are 0 over every fam5 path', () => {
    for (const file of fam5Files) {
      const text = fam4Text(file);
      expect(text.match(/SELECT/g) ?? [], file).toEqual([]);
      expect(text.match(/\bINSERT\s+INTO\b|\bDELETE\s+FROM\b|\bUPDATE\s+\w+\s+SET\b/g) ?? [], file).toEqual([]);
      expect(text, file).not.toContain('executeCommand');
      expect(text, file).not.toContain('planLearningKind');
      expect(text, file).not.toContain('nativeLearningLock');
      expect(text, file).not.toContain("'SEL'");
      expect(text, file).not.toContain('"SEL"');
      expect(text, file).not.toContain("'ECT'");
      expect(text, file).not.toContain('"ECT"');
      expect(text.match(/\.split\(/g) ?? [], file).toEqual([]);
    }
  });
  test('benefit triple retained: presenter caller and purchase-reader successor stay pinned', () => {
    const presenter = 'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/learning/[id]/screen.tsx';
    expect(repoText(presenter), presenter).toContain('@erpx/learning-server/public/benefit-continuation');
    expect(repoText(presenter), presenter).toContain('learningBenefitContinuation(a,');
    expect(fam4Text('public/benefit-continuation.ts')).toContain('@erpx/learning-server/adapters/benefit-continuation');
    expect(fam4Text('public/benefit-continuation.ts')).toContain('@erpx/learning-server/domain/benefit-continuation');
    expect(fam4Text('adapters/benefit-continuation.ts')).toContain('@erpx/learning-server/domain/benefit-continuation');
    expect(fam4Text('adapters/benefit-continuation.ts')).toContain('benefitPurchaseControls');
  });
  test('evaluation pair retained: sole consumer still dispatches through the policy scope', () => {
    const facts = src('people-evaluation-facts.ts');
    expect(facts).toContain("import('@erpx/learning-server/public/evaluation-source-policy')");
    expect(facts).toContain("import('@erpx/learning-server/public/evaluation-source-policy').EvaluationLearningReadScope");
    expect(fam4Text('public/evaluation-source-policy.ts')).toContain('@erpx/learning-server/adapters/evaluation-source-policy');
    expect(fam4Text('adapters/evaluation-source-policy.ts')).toContain('learn.results');
  });
  test('JSON contracts stay Rust-bound at 103/864 and 4/11 with planner successors present', () => {
    const plan = JSON.parse(src('learning-plan-sources.json')) as Record<string, string>;
    expect(Object.keys(plan)).toHaveLength(103);
    expect(selectOccurrences(plan)).toBe(864);
    const native = JSON.parse(src('learning-native-sources.json')) as Record<string, string>;
    expect(Object.keys(native)).toHaveLength(4);
    expect(selectOccurrences(native)).toBe(11);
    const planRust = readFileSync(resolve(srcRoot, 'adapters/native_plan_sql.rs'), 'utf8');
    expect(planRust).toContain('include_str!("learning-plan-sources.json")');
    expect(planRust).toContain('fn plan_people_evaluation_scheduled(');
    expect(planRust).toContain('fn plan_people_evaluation_scheduled_compiled(');
    expect(planRust).toContain('fn kinds()');
    const nativeRust = readFileSync(resolve(srcRoot, 'adapters/learning_native_sources.rs'), 'utf8');
    expect(nativeRust).toContain('include_str!("learning-native-sources.json")');
  });
  test('package exports retained at 32: no pruning while every fam5 caller lives', () => {
    const pkg = JSON.parse(repoText('modules/learning/server/package.json')) as { exports: Record<string, string> };
    expect(Object.keys(pkg.exports)).toHaveLength(32);
    for (const entry of [
      './adapters/benefit-continuation',
      './public/benefit-continuation',
      './domain/benefit-continuation',
      './adapters/evaluation-source-policy',
      './public/evaluation-source-policy',
    ]) expect(pkg.exports, entry).toHaveProperty(entry);
  });
});
