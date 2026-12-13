import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

/**
 * retire.organization.front-company-brand: `frontCompanyFacts.companyBrand`
 * is a slug-only lookup that runs before the Company id is known, so it is
 * planned through the unbound owner route (`nativeOrgUnboundOne`), never the
 * Company-keyed `nativeOrgOne`. The retired TypeScript SQL was:
 *
 *   "SELECT c.id,c.slug,c.display_name," + storefrontBrandColumns + " " +
 *   "FROM organization_nodes c " + storefrontBrandJoin + " " +
 *   "WHERE c.kind='company' AND c.slug=? AND c.status='active'"
 *
 * with storefrontBrandColumns/storefrontBrandJoin from the now-deleted
 * brand front-brand-projection constants. The Rust owner statement must stay
 * byte-identical to that concatenation.
 */
const root = resolve(__dirname, '../../../');
const ts = readFileSync(
  resolve(root, 'modules/organization/server/src/adapters/front-company-facts.ts'),
  'utf8',
);
const rs = readFileSync(
  resolve(root, 'modules/organization/server/src/adapters/organization_owner_write.rs'),
  'utf8',
);

const retiredColumns = 'b.short_name,b.accent_color,b.logo_attachment_id,b.logo_publication_id';
const retiredJoin = 'LEFT JOIN storefront_app_brands b ON b.company_id=c.id';
const retiredSql =
  'SELECT c.id,c.slug,c.display_name,' + retiredColumns + ' ' +
  'FROM organization_nodes c ' + retiredJoin + ' ' +
  "WHERE c.kind='company' AND c.slug=? AND c.status='active'";

const slice = (from: string, to: string) => {
  const start = rs.indexOf(from);
  expect(start, `missing ${from}`).toBeGreaterThanOrEqual(0);
  const end = rs.indexOf(to, start);
  expect(end, `missing ${to} after ${from}`).toBeGreaterThan(start);
  return rs.slice(start, end);
};

describe('front-company brand native cutover', () => {
  test('TypeScript consumer authors no SQL and binds only the slug through the unbound planner', () => {
    expect(ts).not.toMatch(/\bSELECT\s/i);
    expect(ts).not.toContain('db.prepare');
    expect(ts).not.toContain('storefrontBrandColumns');
    expect(ts).not.toContain('storefrontBrandJoin');
    expect(ts).not.toContain('front-brand-projection');
    expect(ts).toContain('nativeOrgUnboundOne');
    expect(ts).toContain("'front_company_brand_by_slug'");
    expect(ts).toContain('[companySlug]');
    // companyBrand has no Company id yet (slug resolves it), so the
    // Company-keyed helper must not be used for this read.
    expect(ts).not.toContain("'front_company_brand'");
    const brandBody = ts.slice(ts.indexOf('async companyBrand'), ts.indexOf('async branch'));
    expect(brandBody).toContain('nativeOrgUnboundOne');
    expect(brandBody).not.toContain('nativeOrgOne<');
  });

  test('retained row shape and sibling Company-keyed reads are unchanged', () => {
    for (const field of [
      'id: string;',
      'slug: string;',
      'display_name: string;',
      'short_name: string | null;',
      'accent_color: string | null;',
      'logo_attachment_id: string | null;',
      'logo_publication_id:string|null;',
    ]) expect(ts).toContain(field);
    expect(ts).toContain("nativeOrgOne<{slug:string}>(db,companyId,'front_company_branch_slug',[companyId,value])");
    expect(ts).toContain("nativeOrgOne<{slug:string}>(db,companyId,'front_company_department_slug',[companyId,value])");
    expect(ts).toContain("'front_company_branch_department_slug'");
    expect(ts).toContain("'front_company_actor_slug'");
  });

  test('Rust owner kind is registered, unbound-planned and SELECT-only with one slug bind', () => {
    expect(rs).toContain('pub const FRONT_COMPANY_BRAND_BY_SLUG: &str = "front_company_brand_by_slug";');
    expect(slice('pub const KINDS', '];')).toContain('FRONT_COMPANY_BRAND_BY_SLUG,');
    expect(slice('const UNBOUND_READS', '];')).toContain('FRONT_COMPANY_BRAND_BY_SLUG,');
    expect(rs).toContain(
      '(FRONT_COMPANY_BRAND_BY_SLUG, "f9edff6a987e8c5ce06f0f24aeea04c262ed241db35dcdbd68f443478ebcf550", 1, true)',
    );

    const arm = rs.match(/FRONT_COMPANY_BRAND_BY_SLUG => \{\s*r#"(?<sql>[^"]*)"#/);
    expect(arm?.groups?.sql, 'missing Rust statement arm').toBe(retiredSql);
    const sql = arm!.groups!.sql;
    expect(sql.split('?')).toHaveLength(2);
    expect(sql).not.toContain(';');
    expect(createHash('sha256').update(sql).digest('hex')).toBe(
      'f9edff6a987e8c5ce06f0f24aeea04c262ed241db35dcdbd68f443478ebcf550',
    );
    // Exact storefront projection, in retired column order.
    expect(sql).toContain(
      'SELECT c.id,c.slug,c.display_name,b.short_name,b.accent_color,b.logo_attachment_id,b.logo_publication_id FROM organization_nodes c LEFT JOIN storefront_app_brands b ON b.company_id=c.id',
    );
    expect(sql).toContain("WHERE c.kind='company' AND c.slug=? AND c.status='active'");
  });
});
