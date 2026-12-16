import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

// The pre-r47 (BEFORE=239) inline literal head. The collaboration guard
// site now dispatches by parameterized deployment context to nativeOrgGuard
// kinds; the exact open/prod SQL bytes are pinned in the Rust registry
// tests. The executive-generation workspace guard TS file is retired: its
// kinds live only in the Rust owner (asserted in the retired test below).
const INLINE = 'EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND ';

describe('Organization read-tail r47 parameterized head', () => {
  test('guard site dispatches deployment context to native guard kinds', () => {
    for (const file of ['collaboration-reply-rollout.ts']) {
      const src = read(file);
      // Parameterized dispatch gates: non-production, engineering-attestation
      // fragment, and compiled-artifact version (see dispatched table below).
      expect(src).toContain("process.env.NODE_ENV!=='production'");
      expect(src).toContain("engineeringVerificationPredicate('engineering_subject.company_id')");
      expect(src).toContain("artifact.softwareVersion==='unbuilt'");
      expect(src).toContain('nativeOrgGuard(');
      expect(src).not.toContain('scheduledFeaturePredicate');
      expect(src).not.toContain('SELECT ');
    }
  });

  test('retired: deleted TS helpers are absent and the native Rust owner keeps the kinds', () => {
    for (const gone of [
      'adapters/organization-column-alias-families.ts',
      'adapters/organization-column-alias-families-r28.ts',
      'adapters/organization-column-alias-families-r29.ts',
      'adapters/organization-column-alias-families-r30.ts',
      'adapters/organization-column-alias-families-r31.ts',
      'adapters/organization-column-alias-families-r37.ts',
      'adapters/organization-read-tail-sources-r40.ts',
      'adapters/organization-read-tail-sources-r41.ts',
      'adapters/organization-read-tail-sources-r43.ts',
      'adapters/organization-read-tail-sources-r44.ts',
      'adapters/organization-read-tail-sources-r45.ts',
      'adapters/organization-read-tail-sources-r48.ts',
      'adapters/organization-read-tail-sources-r49.ts',
      'adapters/organization-read-tail-sources-r50.ts',
      'adapters/organization-read-tail-sources-r51.ts',
      'adapters/organization-read-tail-sources-r55.ts',
      'adapters/organization-read-tail-sources-r56.ts',
      'adapters/organization-read-tail-sources-r57.ts',
      'adapters/organization-read-tail-sources-r59.ts',
      'adapters/organization-read-tail-sources-r60.ts',
      'adapters/organization-read-tail-sources-r61.ts',
      'adapters/organization-read-tail-sources-r62.ts',
      'adapters/organization-read-tail-sources-r63.ts',
      'adapters/inventory-executive-owner-projections.ts',
      'adapters/learning-talent-snapshot-sources.ts',
      'adapters/production-read-projections.ts',
      'adapters/collaboration-messaging-projections.ts',
      'public/inventory-executive-owner-projections.ts',
      'public/learning-talent-snapshot-sources.ts',
      'public/production-read-projections.ts',
      'public/collaboration-messaging-projections.ts',
      'adapters/executive-generation-workspace-guard.ts',
      'public/executive-generation-workspace-guard.ts',
    ]) {
      expect(existsSync(resolve(srcRoot, gone))).toBe(false);
    }
    let nativeRs = '';
    const walkRs = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walkRs(path);
        else if (entry.name.endsWith('.rs')) nativeRs += readFileSync(path, 'utf8');
      }
    };
    walkRs(srcRoot);
    for (const kind of ['production', 'org_guard_conversation_rollout_open', 'org_guard_conversation_rollout_prod', 'org_guard_conversation_rollout_eng', 'org_guard_conversation_rollout_built', 'org_guard_executive_workspace_rollout_open', 'org_guard_executive_workspace_rollout_prod', 'org_guard_executive_workspace_rollout_eng', 'org_guard_executive_workspace_rollout_built', 'org_lock_project_worker_sources', 'org_lock_pms_branch_active', 'org_lock_lifecycle_position_row', 'org_lock_']) expect(nativeRs).toContain(kind);
  });

  test('inline literals are gone, call sites delegate with one bind, locks and native stay untouched', () => {
    const dispatched: [string, string, string, string, string][] = [
      ['collaboration-reply-rollout.ts', 'org_guard_conversation_rollout_open', 'org_guard_conversation_rollout_prod', 'org_guard_conversation_rollout_eng', 'org_guard_conversation_rollout_built'],
    ];
    for (const [file, openKind, prodKind, engKind, builtKind] of dispatched) {
      const src = read(file);
      // Inline worker_company head is gone from the native dispatch. The
      // deployment-context dispatch selects a native guard kind: non-prod
      // (open), engineering fragment (eng, re-validated and pair-rebuilt by
      // the planner), prod-unbuilt (prod) or built artifact (built,
      // release-substituted in the planner); no TS scheduled render remains.
      expect(src).not.toContain(INLINE);
      expect(src).not.toContain('workerCompanyRolloutGuard(');
      expect(src.split(openKind).length - 1).toBe(1);
      expect(src.split(prodKind).length - 1).toBe(1);
      expect(src.split(builtKind).length - 1).toBe(1);
      expect(src.split(engKind).length - 1).toBe(1);
      // One [company] bind per fixed branch: open and the prod/built
      // ternary. The eng branch carries [company, eng] consumed by the planner.
      expect((src.match(/\[company\]/g) ?? []).length).toBe(2);
      expect((src.match(/\[company,eng\]/g) ?? []).length).toBe(1);
      expect(src).not.toContain('scheduledFeaturePredicate');
    }
    // LOCK TABLE, FOR SHARE/FOR UPDATE and spaced JOIN constants stay byte-identical.
    expect(read('project-worker-startup-sources.ts')).toContain("'org_lock_project_worker_sources'");
    expect(read('pms-command-facts.ts')).toContain("'org_lock_pms_branch_active'");
    expect(read('people-lifecycle-facts.ts')).toContain("'org_lock_lifecycle_position_row'");
    for (const f of ['organization-drafts.ts', 'pos-core-facts.ts', 'finance-starter-sources.ts']) {
      expect(read(f)).toContain('org_lock_');
    }
    expect(read('organization-nodes-spaced-projections.ts')).toContain('"id", "kind", "slug"');
  });

});
