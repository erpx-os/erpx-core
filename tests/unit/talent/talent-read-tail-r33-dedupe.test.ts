import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const root = resolve(__dirname, '../../..');
const adapters = resolve(root, 'modules/talent/server/src/adapters');
const srcRoot = resolve(root, 'modules/talent/server/src');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const at = (rel: string) => readFileSync(resolve(root, rel), 'utf8');

// retire.talent.read-tail-r33 zero-residual reconciliation (OCW984).
// The round-33 SELECT-head family was drained by the mounted native
// owner reads: no TypeScript statement remains in the Talent owner.
// Every kind spelled in TS is planned by the Rust registry
// (native_talent_read_sql.rs / native_talent_write_sql.rs), and every
// retained public bridge still has a live out-of-owner importer.

const walkTs = (dir: string): string[] => {
  const files: string[] = [];
  for (const e of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
    const p = resolve(dir, e.name);
    if (e.isDirectory()) files.push(...walkTs(p));
    else if (e.name.endsWith('.ts')) files.push(p);
  }
  return files;
};

const KIND = /talent_(?:rd|gd|write)_[a-z0-9_]+/g;
const tsKinds = new Set<string>();
for (const f of walkTs(srcRoot)) for (const m of readFileSync(f, 'utf8').match(KIND) ?? []) tsKinds.add(m);

const rustKinds = new Set<string>();
for (const f of ['native_talent_read_sql.rs', 'native_talent_write_sql.rs']) {
  for (const m of src(f).match(/talent_(?:rd|gd|write)_[a-z0-9_]+/g) ?? []) rustKinds.add(m);
}

describe('Talent read-tail r33 zero-residual reconciliation', () => {
  test('no round-specific r33 source and zero TypeScript statements remain', () => {
    expect(existsSync(resolve(adapters, 'talent-read-tail-r33-sources.ts'))).toBe(false);
    const files = walkTs(srcRoot);
    expect(files.length).toBeGreaterThan(20);
    for (const f of files) {
      const body = readFileSync(f, 'utf8');
      expect(body.match(/\bSELECT\b/g) ?? [], f).toHaveLength(0);
      expect(body, f).not.toMatch(/\bINSERT INTO\b|\bDELETE FROM\b|\bCREATE TABLE\b|\bDROP TABLE\b|FOR\s+UPDATE|LOCK\s+TABLE/i);
    }
  });

  test('every TS-spelled kind and every dynamic source-image kind is Rust-owned', () => {
    // 26: retire.talent.residual-writers deleted the hire-facts factory;
    // its seven hire kinds moved to the people-payroll consumer
    // (pinned below and in the r29 union census).
    expect(tsKinds.size).toBe(26);
    for (const k of tsKinds) expect(rustKinds.has(k), k).toBe(true);
    // purchases.ts composes `talent_rd_${target.kind}_source_image(_file)`
    // and the matching `talent_gd_*` witness for six target families.
    for (const target of ['candidate', 'requisition', 'offer', 'handoff', 'application', 'proposal'])
      for (const prefix of ['talent_rd', 'talent_gd'])
        for (const suffix of ['', '_file'])
          expect(rustKinds.has(`${prefix}_${target}_source_image${suffix}`), `${prefix}_${target}_source_image${suffix}`).toBe(true);
    expect(src('purchases.ts')).toContain('`talent_rd_${target.kind}_source_image${file?"_file":""}`');
    expect(src('purchases.ts')).toContain('`talent_gd_${target.kind}_source_image${file?"_file":""}`');
  });

  test('each retained public bridge keeps a live out-of-owner importer', () => {
    const importers: Record<string, string> = {
      'attachment-purchases': 'modules/files/server/src/adapters/attachments/service.ts',
      'attachment-read': 'modules/files/server/src/adapters/attachments/service.ts',
      'candidate-privacy-workspace': 'modules/talent/ui/src/components/candidate-privacy-page.tsx',
      'executive-evidence-sources': 'platform/runtime/server/src/adapters/executive/talent-evidence.ts',
      'executive-metric-projections': 'platform/runtime/server/src/adapters/executive/metrics.ts',
      'metric-purchases': 'platform/runtime/server/src/adapters/executive/metrics.ts',
      'native-talent-detail-page': 'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/talent/[id]/screen.tsx',
      'native-talent-read': 'modules/people-payroll/server/src/adapters/people-handoffs.ts',
      'package-obligations': 'modules/commercial/server/src/adapters/owner-package-obligations.ts',
      'product-entry': 'modules/identity-access/server/src/adapters/product-workspace.ts',
      'product-presentation-request': 'modules/talent/ui/src/components/hire-handoff-page.tsx',
      'rules/product-entry': 'modules/work-projection/ui/src/lib/destination-registry.ts',
    };
    for (const [mod, rel] of Object.entries(importers)) {
      expect(existsSync(resolve(root, rel)), rel).toBe(true);
      expect(at(rel), `${mod} <- ${rel}`).toContain(`talent-server/public/${mod}`);
    }
  });

  test('the hire-facts factory is deleted; production uses the native port directly', () => {
    // retire.talent.residual-writers: the people-payroll repository is
    // the sole consumer home and calls the native transport directly.
    expect(existsSync(resolve(adapters, 'people-hire-handoff-facts.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/talent/server/src/public/people-hire-handoff-facts.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/talent/server/src/public/purchases.ts'))).toBe(false);
    for (const rel of [
      'modules/people-payroll/server/src/adapters/people-handoffs.ts',
      'modules/people-payroll/server/src/adapters/hire-handoff-pay-group.ts',
      'modules/people-payroll/server/src/adapters/hire-handoff-workspace.ts',
    ]) {
      expect(at(rel), rel).not.toContain('people-hire-handoff-facts');
      expect(at(rel), rel).not.toContain('peopleHireHandoffFacts');
    }
    expect(at('modules/people-payroll/server/src/adapters/people-handoffs.ts')).toContain('@erpx/talent-server/public/native-talent-read');
    expect(at('modules/people-payroll/server/src/adapters/people-handoffs.ts')).toContain('talent_rd_consume_hire_candidate_lock');
    expect(at('tests/unit/talent/native-talent-requisition-transport.test.ts')).not.toContain('peopleHireHandoffFacts');
  });
});
