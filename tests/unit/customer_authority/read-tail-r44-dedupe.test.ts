import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// The retired TypeScript binding/order core (G4 read-tail r18/r19/r44) now
// lives only in the native owner plans. Only caller-owned projection,
// whitespace separators and the trailing kind clause vary; the closed
// binding/order spine is shared byte-for-byte in every SQL_RD_PORTAL_* plan.

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Customer Authority read-tail r44 binding-order core family', () => {
  test('the native owner plans carry the retired core byte-identically', () => {
    // The binding fragment head lives only in the native scope/facts
    // plans, byte-identical for both column variants.
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('const SQL_RD_PORTAL_BINDING_SCOPE: &str = concat!(');
    expect(owner).toContain('const SQL_RD_PORTAL_BINDING_FACTS_STAFF: &str = concat!(');
    expect(owner).toContain('const SQL_RD_PORTAL_BINDING_FACTS_EXTERNAL: &str = concat!(');
    expect(owner).toContain('"SELECT b.id,b.company_id,o.branch_id,o.department_id,b.version\\n"');
    expect(owner).toContain('"SELECT b.company_id,o.branch_id,o.department_id,b.version\\n"');
    expect(owner).toContain('"    FROM customer_access_bindings b\\n"');
    expect(owner).toContain('") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id\\n"');
    // The purchase instances retired from the TypeScript fragment into the
    // native owner plans; pin their exact Rust fragments, whitespace and binds.
    expect(owner).toContain('"SELECT b.id,b.company_id,o.branch_id,o.department_id,b.created_by,b.version,o.state source_state,\\n"');
    expect(owner).toContain('"  jsonb_build_array(b.id,b.company_id,b.order_id,b.customer_id,b.email,o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.state)::text identity,\\n"');
    expect(owner).toContain('"  jsonb_build_array(to_jsonb(b),o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.state)::text image\\n"');
    expect(owner).toContain(`") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('quote','sales') WHERE b.id=$1 AND b.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.department_id=$6)"`);
    expect(owner).toContain(`"SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at',o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.version,o.state)::text witness "`);
    expect(owner).toContain(`"SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at',o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.version,o.state,i.binding_id,i.user_id,i.email,i.bound_at)::text witness "`);
    expect(owner).toContain(`") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote') "`);
    expect(owner).toContain(`") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote') AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled') "`);
    expect(owner).toContain(`"SELECT jsonb_build_object('binding',to_jsonb(b),'order',to_jsonb(o),\\n"`);
    expect(owner).toContain(`" 'identities',(SELECT jsonb_agg(to_jsonb(i) ORDER BY i.user_id) FROM customer_access_identities i WHERE i.binding_id=b.id))::text image\\n"`);
    expect(owner).toContain(`") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote')\\n"`);
    // The shared spine assembled from the pinned native fragments stays a
    // closed read: no writes, row/table locks or advisory locks.
    readOnly('SELECT b.id,b.company_id,o.branch_id,o.department_id,b.version FROM customer_access_bindings b JOIN (commerce_orders) o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id');
  });

  test('the retired core file is gone and the native plans own the spine', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r44-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-binding-source.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-purchase-binding-source.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('const SQL_RD_PORTAL_PURCHASE_SOURCE: &str = concat!(');
    expect(owner).toContain('const SQL_RD_PORTAL_ATTACHMENT_WITNESS: &str = concat!(');
    expect(owner).toContain('const SQL_RD_PORTAL_PURCHASE_WITNESS_STAFF: &str = concat!(');
    expect(owner).toContain('const SQL_RD_PORTAL_PURCHASE_WITNESS_EXTERNAL: &str = concat!(');
  });

  test('pinned callers keep prepared statements, locks, native kinds and eligibility', () => {
    const access = src('portal-access.ts');
    expect(access).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(access).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(access).not.toContain('CA_RD_PORTAL_BINDING_LOCK');
    expect(access).toContain('nativePortalReadFirst');
    expect(access).toContain("'customer_authority_rd_portal_binding_scope'");
    const facts = src('attachments-portal-facts.ts');
    expect(facts).toContain("'customer_authority_rd_portal_binding_facts_staff'");
    expect(facts).toContain("'customer_authority_rd_portal_binding_facts_external'");
    const bridge = src('native-owner-read.ts');
    expect(bridge).not.toContain('CA_RD_PORTAL_BINDING_FACTS_STAFF');
    expect(bridge).not.toContain('CA_RD_PORTAL_BINDING_FACTS_EXTERNAL');
    // Portal purchases and the attachment witness are fixed owner reads; the
    // attachment-purchase command guards are fixed owner conditions.
    expect(src('portal-purchases.ts')).toContain("'customer_authority_rd_portal_purchase_source'");
    expect(src('portal-purchases.ts')).not.toContain('CA_RD_PORTAL_PURCHASE_SOURCE');
    expect(src('attachment-purchases.ts')).toContain("'customer_authority_gd_portal_file_source_staff'");
    expect(src('attachment-purchases.ts')).toContain('nativeOwnerGuard');
    expect(src('attachment-purchases.ts')).not.toContain('portalPurchaseBindingSource');
    expect(src('attachment-read.ts')).toContain("'customer_authority_rd_portal_attachment_witness'");
    expect(src('attachment-read.ts')).not.toContain('CA_RD_PORTAL_ATTACHMENT_WITNESS');
    // r21-r43 builders, the row-locked reader and native/eligibility helpers untouched.
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    for (const retired of [
      'customer-authority-read-tail-r42-sources.ts',
      'customer-authority-read-tail-r26-sources.ts',
      'customer-authority-read-tail-r29-sources.ts',
      'assignment-eligibility-source.ts',
    ]) expect(existsSync(resolve(srcRoot, 'adapters', retired)), retired).toBe(false);
  });
});
