import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const repo = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(repo, path), 'utf8');
const exists = (path: string) => existsSync(resolve(repo, path));

const PROJECTION = 'modules/field-service/server/src/adapters/final_root_projection.rs';
const CONSUMER = 'modules/field-service/server/src/adapters/final_root_consumer.rs';
const CONSUMER_TEST = 'tests/unit/field_service/rust-final-root-consumer.test.rs';
const PROJECTION_TEST = 'tests/unit/field_service/rust-final-root-projection.test.rs';
// Cross-owner consumer (read-only here); its TS scopedProjection copy is
// deleted, Rust native read kinds own the SQL text.
const SOURCE = 'modules/customer-360/server/src/adapters/customer-read-sources.ts';

const SCOPE = 'g.company_id=? AND (?::text IS NULL OR g.branch_id=?) AND (?::text IS NULL OR g.department_id=?)';

describe('field_service shared projection sources are native-owned', () => {
  test('the retired in-path TS projection authority stays deleted', () => {
    expect(exists('modules/field-service/server/src/adapters/final-root-owner-projection-sources.ts')).toBe(false);
    expect(exists('modules/field-service/server/src/public/final-root-owner-projection-sources.ts')).toBe(false);
    expect(exists('modules/field-service/server/src/adapters/executive-metric-projections.ts')).toBe(false);
    expect(exists('modules/field-service/server/src/public/executive-metric-projections.ts')).toBe(false);
    for (const file of [
      'modules/field-service/server/src/adapters/record-purchases.ts',
      'modules/field-service/server/src/adapters/finance-record-sources.ts',
      'modules/field-service/server/src/public/record-purchases.ts',
      'modules/field-service/server/src/public/finance-record-sources.ts',
    ]) expect(exists(file), file).toBe(false);
  });

  test('all five projection sources are owner-fixed Rust statements, not TS authority', () => {
    const rust = read(PROJECTION);
    expect(rust).toContain('pub enum FinalRootProjectionSource');
    expect(rust).toContain('pub const ALL: [Self; 5]');
    for (const variant of ['Agreements', 'AgreementEvents', 'BillingReleases', 'OrderEvents', 'Orders']) {
      expect(rust, variant).toContain(`Self::${variant} =>`);
    }
    expect(rust).not.toContain('include_str!');
    const test = read(PROJECTION_TEST);
    expect(test).toContain('const NATIVE_SQL: [(FinalRootProjectionSource, &str); 5]');
    expect(test).toContain('native_sql_matches_the_native_owned_oracle_statements');
    expect(test).not.toContain('TS_AUTHORITY');
    expect(test).not.toContain('include_str!');
  });

  test('native scoped_service composition matches the retained cross-owner binding shape', () => {
    const consumer = read(CONSUMER);
    expect(consumer).toContain('SELECT g.id,g.customer_id,g.branch_id,g.department_id FROM ({}) g WHERE ' + SCOPE);
    expect(consumer).toContain('FinalRootProjectionSource::Agreements.sql()');
    expect(consumer).toContain('A caller supplies a scope,');
    const test = read(CONSUMER_TEST);
    expect(test).toContain('CONSUMER_SCOPED_SERVICE_SUFFIX: &str =\n    ") g WHERE ' + SCOPE + '"');
    expect(test).toContain('scope_binding_order_matches_the_ts_consumer');
    const tokens = test.replace(/\s+/g, '');
    expect(tokens).toContain('[Some("company"),Some("branch-1"),Some("branch-1"),Some("dept-1"),Some("dept-1"),]');
    expect(tokens).toContain('[Some("company"),None,None,None,None]');
    // Post-deletion truth: the Customer 360 TS copy is cut too — no SCOPE
    // SQL text and no scopedProjection field_service binding remain; Rust
    // native read kinds own the SQL (bind order pinned above).
    const source = read(SOURCE);
    expect(source).not.toContain(SCOPE);
    expect(source).not.toContain("scopedProjection('g.id,g.customer_id,g.branch_id,g.department_id', 'field_service_agreements g'");
  });

  test('finance lineage and single-order source remain owner-owned Rust ports', () => {
    expect(read('modules/field-service/server/src/adapters/finance_lineage.rs')).toContain('pub const FIELD_FINANCE_SOURCES_JSON: &str = r##"');
    expect(read('modules/field-service/server/src/adapters/finance_lineage.rs')).not.toContain('include_str!("finance-lineage-sources.json")');
    expect(exists('modules/field-service/server/src/adapters/finance-lineage-sources.json')).toBe(false);
    expect(read('modules/field-service/server/src/public/finance_lineage.rs')).toContain('field_finance_source');
    expect(read('modules/field-service/server/src/adapters/source_record.rs')).toContain('pub async fn read_source_record');
    expect(read('modules/field-service/server/src/public/source_record.rs')).toContain('read_source_record');
  });

  test('retirement:ts-statements stays 0 in both in-path TS surfaces (BEFORE=0)', () => {
    for (const root of ['modules/field-service/server/src', 'modules/field-service/ui/src']) {
      const files: string[] = [];
      const walk = (dir: string) => {
        for (const entry of readdirSync(resolve(repo, dir), { withFileTypes: true })) {
          const path = `${dir}/${entry.name}`;
          if (entry.isDirectory()) walk(path);
          else if (entry.name.endsWith('.ts')) files.push(path);
        }
      };
      walk(root);
      let total = 0;
      for (const file of files) total += (read(file).match(/SELECT /g) ?? []).length;
      expect(total, root).toBe(0);
    }
  });
});
