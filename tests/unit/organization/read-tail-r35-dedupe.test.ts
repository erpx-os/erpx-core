import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { ownerProjection } from '../../../modules/organization/server/src/adapters/organization-column-alias-families-r35';

const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const finalRoot = read('final-root-owner-projection-sources.ts');
const org = read('org-sources.ts');
const platform = read('platform-owner-projection-sources.ts');
const talent = read('talent-settlement-sources.ts');

describe('Organization read-tail r35 bare owner projection family', () => {
  test('ownerProjection renders byte-identical SQL to every replaced literal', () => {
    expect(ownerProjection('"department_id","company_id","person_id","version","updated_by","updated_at"','department_heads')).toBe(
      'SELECT "department_id","company_id","person_id","version","updated_by","updated_at" FROM department_heads');
    expect(ownerProjection('"id","engagement_id","previous_level_id","level_id","actor_id","reason","command_id","created_at","insertion_order"','staff_level_history')).toBe(
      'SELECT "id","engagement_id","previous_level_id","level_id","actor_id","reason","command_id","created_at","insertion_order" FROM staff_level_history');
    expect(ownerProjection('"id","company_id","code","name","rank","active","version","created_at","updated_at","level_number"','staff_levels')).toBe(
      'SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels');
    expect(ownerProjection('"company_id","version","exceptions_json","reason","updated_by","updated_at"','spending_approval_templates')).toBe(
      'SELECT "company_id","version","exceptions_json","reason","updated_by","updated_at" FROM spending_approval_templates');
    expect(ownerProjection('"id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision"','organization_nodes')).toBe(
      'SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes');
    expect(ownerProjection('"id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required"','organization_positions')).toBe(
      'SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions');
    expect(ownerProjection('"company_id","status","version"','company_business_acceptance')).toBe(
      'SELECT "company_id","status","version" FROM company_business_acceptance');
    expect(ownerProjection('id,company_id,branch_id,kind,status','organization_nodes')).toBe(
      'SELECT id,company_id,branch_id,kind,status FROM organization_nodes');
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
      'adapters/last-audit-owner-projection-sources.ts',
      'public/last-audit-owner-projection-sources.ts',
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
    for (const kind of ['department_id', 'company_id', 'person_id', 'updated_by', 'updated_at', 'department_heads', 'engagement_id', 'previous_level_id', 'level_id', 'actor_id', 'command_id', 'created_at', 'staff_level_history', 'level_number', 'spending_template_publish', 'spending_template_read', 'spending_approval_templates', 'exceptions_json']) expect(nativeRs).toContain(kind);
  });

  test('remaining spaced JOIN clause stays byte-identical', async () => {
    const spaced = await import('../../../modules/organization/server/src/adapters/organization-nodes-spaced-projections');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('JOIN', 'c')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('JOIN', 'n')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('JOIN', 'b')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b');
  });

  test('inline bare-projection literals are gone and each source map delegates', async () => {
    for (const sql of [
      'SELECT "department_id","company_id","person_id","version","updated_by","updated_at" FROM department_heads',
      'SELECT "id","engagement_id","previous_level_id","level_id","actor_id","reason","command_id","created_at","insertion_order" FROM staff_level_history',
      'SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels',
      'SELECT "company_id","version","exceptions_json","reason","updated_by","updated_at" FROM spending_approval_templates',
      'SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes',
      'SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions',
      'SELECT "company_id","status","version" FROM company_business_acceptance',
      'SELECT id,company_id,branch_id,kind,status FROM organization_nodes',
    ]) {
      for (const src of [finalRoot, org, platform, talent]) expect(src).not.toContain(sql);
    }
    for (const src of [finalRoot, org, platform]) expect(src.split('ownerProjection(').length - 1).toBeGreaterThanOrEqual(1);
    // W296 retired the talent placements TS literal; only the native lock stays.
    expect(talent).not.toContain('ownerProjection(');
    expect(talent).not.toContain('talentSettlementPlacements');
    expect(talent).not.toContain('SELECT id,company_id,branch_id,kind,status FROM organization_nodes');

    const { ORG_NODES_SOURCE, ORG_POSITIONS_SOURCE } = await import('../../../modules/organization/server/src/adapters/org-sources');
    const { finalRootOwnerProjectionSources } = await import('../../../modules/organization/server/src/adapters/final-root-owner-projection-sources');
    const { platformOwnerProjectionSources } = await import('../../../modules/organization/server/src/adapters/platform-owner-projection-sources');
    const ownerWrite = read('organization_owner_write.rs');
    expect(ORG_NODES_SOURCE).toBe(ownerProjection('"id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision"','organization_nodes'));
    expect(ORG_POSITIONS_SOURCE).toBe(ownerProjection('"id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required"','organization_positions'));
    expect(finalRootOwnerProjectionSources.department_heads).toBe(ownerProjection('"department_id","company_id","person_id","version","updated_by","updated_at"','department_heads'));
    expect(finalRootOwnerProjectionSources.staff_level_history).toBe(ownerProjection('"id","engagement_id","previous_level_id","level_id","actor_id","reason","command_id","created_at","insertion_order"','staff_level_history'));
    expect(finalRootOwnerProjectionSources.staff_levels).toBe(ownerProjection('"id","company_id","code","name","rank","active","version","created_at","updated_at","level_number"','staff_levels'));
    expect(ownerWrite).toContain('INSERT INTO spending_approval_templates(company_id,version,exceptions_json,reason,updated_by,updated_at)');
    expect(platformOwnerProjectionSources.company_business_acceptance).toBe(ownerProjection('"company_id","status","version"','company_business_acceptance'));
    expect(ownerWrite).toContain('ORG_LOCK_TALENT_SETTLEMENT_PLACEMENTS');
    expect(ownerWrite).toContain('org_lock_talent_settlement_placements');
    expect(talent).not.toContain('talentSettlementPlacements');
  });

  test('locks and native-read-tail guarantees are retained', () => {
    const talent = read('talent-settlement-sources.ts');
    expect(talent).toContain("'org_lock_talent_settlement_placements'");
    for (const src of [finalRoot, org, platform, talent]) expect(src).not.toContain('UPDATE ');
  });
});

describe('Organization read-tail r35 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r35 BEFORE=272 baseline', () => {
    let space = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) space += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(space).toBeLessThanOrEqual(265);
    expect(space).toBeLessThan(272);
  });
});
