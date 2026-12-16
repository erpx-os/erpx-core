import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (text: string, needle: string) => text.split(needle).length - 1;

// R8W174 fold: the six startup-entry statements (four fixed sql() kinds and
// the two production templates) each spelled out the 614-byte head, a
// branch/non-branch finance segment, one scheduled segment and the
// 3341-byte purchase tail. They now render from single segment consts; the
// EXPECTED table below stays the independent byte oracle, so the Rust
// `r34_sql_is_byte_identical_with_expected_binds` test proves the rendered
// SQL is unchanged by the fold.
describe('POS read-tail r34 registry, fold and TS retirement', () => {
  test('mounts 41 kinds with 35 static EXPECTED literals in the Rust registry', () => {
    const r34 = read('read_tail_r34_reads.rs');
    expect(r34).toContain('pub const KINDS: &[&str] = &[');
    expect(r34).toContain('assert_eq!(KINDS.len(), 41);');
    expect(r34).toContain('assert_eq!(EXPECTED.len(), 35);');
    const owner = read('owner_writes.rs');
    expect(owner).toContain('crate::adapters::read_tail_r34_reads::KINDS.len(), 41');
    expect(owner).toContain('fn read_tail_r34_kinds_are_mounted()');
    // Non-startup literals stay byte-present in their sql() arms.
    expect(r34).toContain('"EXISTS(SELECT 1 FROM pos_sales WHERE id=? AND company_id=? AND version=?)"');
    expect(r34).toContain('"LOCK TABLE pos_sales,pos_registers,pos_settings,pos_shifts');
    expect(r34).toContain('WITH purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint observed_at) SELECT s.id FROM pos_sales s');
  });

  test('startup segments are folded to one definition each, bytes unchanged', () => {
    const r34 = read('read_tail_r34_reads.rs');
    for (const name of [
      'STARTUP_HEAD', 'STARTUP_FIN_BRANCH', 'STARTUP_FIN_NONBRANCH',
      'STARTUP_SCHED_DEV', 'STARTUP_SCHED_UNBUILT', 'STARTUP_SCHED_SLOT', 'STARTUP_PURCHASE_TAIL',
    ]) expect(count(r34, `const ${name}: &str =`)).toBe(1);
    // The purchase tail (one `manufacturing` probe per spelling) survives
    // only in the single folded const plus the four EXPECTED oracle rows.
    expect(count(r34, "purchase.package_id='manufacturing'")).toBe(5);
    expect(count(r34, "'holding','branch')\n  AND (")).toBe(5);
    // The four fixed kinds render from the folded builders, and the two
    // production templates keep exactly the one scheduled slot.
    for (const fn of ['startup_branch_sql', 'startup_nonbranch_sql', 'startup_prod_unbuilt_branch_sql', 'startup_prod_unbuilt_nonbranch_sql'])
      expect(r34).toContain(`=> ${fn}(),`);
    expect(r34).toContain('fn startup_prod_branch_template()');
    expect(r34).toContain('fn startup_prod_nonbranch_template()');
    expect(r34).toContain('template.matches("__POS_SCHEDULED__").count(), 1');
    expect(r34).not.toContain('const SQL_STARTUP_ENTRY_PROD_BRANCH_TEMPLATE');
    expect(r34).not.toContain('const SQL_STARTUP_ENTRY_PROD_NONBRANCH_TEMPLATE');
  });

  test('no retired r34 literal remains in any POS TypeScript file', () => {
    const retired = [
      'SELECT company_id,branch_id,NULL::text department_id,version FROM pos_sales',
      'LOCK TABLE pos_sales,pos_registers',
      "SELECT jsonb_build_object('image',to_jsonb(image),'catalog',to_jsonb(catalog)",
      'AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id',
    ];
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          for (const literal of retired) expect(text, path).not.toContain(literal);
        }
      }
    };
    walk(srcRoot);
  });

  test('every r34 kind delegates through the native TS bridge', () => {
    const bridge = read('native-pos-core-statement.ts');
    for (const fn of [
      'nativePosAttachmentOwnerStatement', 'nativePosAttachmentGuard', 'nativePosAttachmentVersionStep',
      'nativePosPackageObligationLock', 'nativePosProductImageReadStatement', 'nativePosProductImageLock',
      'nativePosStartupSourceStateStatement', 'nativePosRecordSourceSaleLock',
      'nativePosRecordSourceSaleReadStatement', 'nativePosRecordSourceSaleGuard',
      'nativePosMetricHistoryScopeStatement', 'nativePosStartupEntryAutoStatement',
      'nativePosProductImageSourceStatement', 'nativePosPmsRolloutFactsStatement',
      'nativePosExecutiveMetricPlan', 'nativePosAttachmentPolicyProductStatement',
      'nativePosAttachmentBackfillImagesStatement',
    ]) expect(bridge, fn).toContain(fn);
    for (const kind of [
      "'pos_lock_package_obligation_sources'", "'pos_read_product_image'", "'pos_lock_product_image_read'",
      "'pos_read_startup_source_state'", "'pos_lock_record_source_sale'", "'pos_read_record_source_sale'",
      "'pos_record_source_sale_guard'", "'pos_read_metric_history_scope'",
      "'pos_read_startup_entry_auto_branch'", "'pos_lock_product_image_source'",
      "'pos_read_pms_rollout_facts'", "'pos_read_attachment_policy_product'", "'pos_read_attachment_backfill_images'",
    ]) expect(bridge).toContain(kind);
  });

  test('POS TS SELECT census is the two comment mentions and nothing runnable', () => {
    const perFile: Record<string, number> = {};
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          const n = (text.match(/SELECT /g) ?? []).length;
          if (n > 0) perFile[path.slice(srcRoot.length + 1)] = n;
        }
      }
    };
    walk(srcRoot);
    expect(perFile).toEqual({
      'adapters/native-pos-core-statement.ts': 1,
      'adapters/room-charge-reversal-queue.ts': 1,
    });
    // Both remaining mentions sit inside block comments, never in code.
    for (const [file, text] of [
      ['native-pos-core-statement.ts', read('native-pos-core-statement.ts')],
      ['room-charge-reversal-queue.ts', read('room-charge-reversal-queue.ts')],
    ] as const) {
      const lines = text.split('\n').filter((line) => line.includes('SELECT '));
      expect(lines, file).toHaveLength(1);
      expect(lines[0]!.trimStart().startsWith('*'), file).toBe(true);
    }
  });
});
