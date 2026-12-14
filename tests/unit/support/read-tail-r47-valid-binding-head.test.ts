import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const totalSelects = () => {
  let total = 0;
  for (const rel of readdirSync(srcRoot, { recursive: true })) {
    if (!String(rel).endsWith('.ts')) continue;
    total += readFileSync(resolve(srcRoot, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
  }
  return total;
};

/** r47: the shared column-projection head renderer (`readTailR43ColumnsFromSql`)
 * and its only caller (`portalValidBindingRead`, which composed
 * `SELECT ${columns} FROM (${fragment}) binding` in TypeScript) are retired.
 * The valid-binding fragment is composed inside the native staff binding,
 * workspace and verified-customer binding kinds; the TS sources keep only
 * the installed, ticket-image and portal-image native reads. */
describe('support read-tail r47 valid-binding head retirement', () => {
  test('the renderer file and its dead caller are gone and no source imports it', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r43-sql.ts'))).toBe(false);
    const sources = src('ticket-portal-sources.ts');
    expect(sources).not.toContain('portalValidBindingRead');
    expect(sources).not.toContain('readTailR43ColumnsFromSql');
    expect(sources).not.toContain('nativeSupportReadFragment');
    expect(sources).toContain('support_rd_ticket_portal_installed');
    expect(sources).toContain('support_rd_ticket_portal_ticket_image');
    expect(sources).toContain('support_rd_ticket_portal_image_full');
    for (const name of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (!name.endsWith('.ts')) continue;
      const text = readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
      expect(text, name).not.toContain('read-tail-r43-sql');
      expect(text, name).not.toContain('readTailR43ColumnsFromSql');
      expect(text, name).not.toContain('portalValidBindingRead');
    }
  });

  test('the native kinds own the valid-binding head and every tail', () => {
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";');
    expect(registry).toContain('assert!(read_statement(kind).is_none(), "deregistered fragment kinds are not executable reads");');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_BINDING: &str = "support_rd_ticket_portal_binding";');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_WORKSPACE: &str = "support_rd_ticket_portal_workspace";');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING: &str = "support_rd_ticket_portal_customer_binding";');
    expect(registry).toContain('assert_eq!(SQL_TICKET_PORTAL_VALID_BINDINGS.matches(\'?\').count(), 0);');
    expect(registry).toContain('assert_eq!(STATEMENTS.len(), 72);');
    const customer = src('ticket-portal-customer.ts');
    expect(customer).toContain('support_rd_ticket_portal_customer_binding');
    expect(customer).not.toContain('portalValidBindingRead');
  });

  test('locks stay native and the fragment transport is deregistered', () => {
    const bridge = src('native-support-read.ts');
    expect(bridge).not.toContain('support_rd_ticket_portal_valid_bindings');
    expect(bridge).not.toContain('support_rd_ticket_portal_customer_purchase');
    expect(bridge).not.toContain('nativeSupportReadFragment');
    expect(bridge).not.toContain('support_lock_ticket_portal_unit');
    expect(bridge).not.toContain('support_lock_ticket_portal_company');
    const locks = src('native_support_lock_sql.rs');
    expect(locks).toContain('pub const LOCK_TICKET_PORTAL_UNIT: &str = "support_lock_ticket_portal_unit";');
    expect(locks).toContain('pub const LOCK_TICKET_PORTAL_COMPANY: &str = "support_lock_ticket_portal_company";');
    expect(bridge).not.toContain('SUPPORT_RD_TICKET_WORK');
    expect(bridge).not.toContain('SUPPORT_RD_INCIDENT_WORK');
    const ticket = src('support-ticket-read.ts');
    expect(ticket).toContain("nativeSupportLock('support_lock_ticket_source_row'");
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r44-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r45-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
  });

  test('retirement:ts-statements drops to 0 (R8W471 bridge token retirement)', () => {
    // R8W471 retired the bridge doc-comment token; none remain. The
    // cross-module tickets projection and the r43 renderer token were
    // already retired (family-5 cutover).
    expect(totalSelects()).toBe(0);
    expect(totalSelects()).toBeLessThan(24);
  });
});

/** retire.support.next-read-family-3 verification: the recorded blocker
 * ("EvidenceSelect 25->24; next needs bind-shape/source-id-set contract
 * change") has landed. The executive ticket-evidence and metric kinds
 * consume POS/asset/PMS source-id sets as JSON-array binds
 * (`jsonb_array_elements_text(?::jsonb)`) in the native registry, the POS/PMS
 * source-id reads are fixed-arity native kinds, and no Support TypeScript
 * source prepares or queries SQL. R8W471 retired the last bridge
 * doc-comment token (see above). */
describe('support next-read-family-3 source-id-set contract', () => {
  test('the bind-shape/source-id-set contract is native and fixed-arity', () => {
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const RD_EXEC_TICKET_EVIDENCE_SEARCH_OPEN: &str = "support_rd_exec_ticket_evidence_search_open";');
    expect(registry).toContain('pub const RD_EXEC_TICKET_METRIC: &str = "support_rd_exec_ticket_metric";');
    expect(registry).toContain('jsonb_array_elements_text(?::jsonb)');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_POS_IDS_ENFORCED: &str = "support_rd_ticket_source_pos_ids_enforced";');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_PMS_IDS_ENFORCED: &str = "support_rd_ticket_source_pms_ids_enforced";');
    expect(registry).toContain('pub const RD_EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE: &str = "support_rd_exec_ticket_evidence_search_overdue";');
    expect(registry).toContain('pub const RD_EXEC_TICKET_EVIDENCE_READ_OPEN: &str = "support_rd_exec_ticket_evidence_read_open";');
    expect(registry).toContain('pub const RD_EXEC_TICKET_EVIDENCE_READ_OVERDUE: &str = "support_rd_exec_ticket_evidence_read_overdue";');
    const bridge = src('native-support-read.ts');
    expect(bridge).not.toContain("'support_rd_exec_ticket_metric': 16,");
    expect(bridge).not.toContain("'support_rd_exec_ticket_evidence_search_open': 18,");
    expect(bridge).not.toContain("'support_rd_exec_ticket_evidence_search_overdue': 18,");
    expect(bridge).not.toContain("'support_rd_exec_ticket_evidence_read_open': 12,");
    expect(bridge).not.toContain("'support_rd_exec_ticket_evidence_read_overdue': 12,");
    const policy = src('ticket-source-read-policy.ts');
    expect(policy).toContain("'support_rd_ticket_source_pos_ids_enforced'");
    expect(policy).toContain("'support_rd_ticket_source_pms_ids_enforced'");
    expect(policy).not.toContain("map(() => '?')");
  });

  test('executed TypeScript SQL in Support is zero and no SELECT token remains', () => {
    const filesWithSelect: string[] = [];
    for (const rel of readdirSync(srcRoot, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const text = readFileSync(resolve(srcRoot, String(rel)), 'utf8');
      const name = String(rel).replaceAll('\\', '/');
      expect(text, name).not.toContain('.prepare(');
      expect(text, name).not.toContain('.query(');
      if (text.includes('SELECT ')) filesWithSelect.push(name);
    }
    expect(filesWithSelect.sort()).toEqual([]);
    expect(totalSelects()).toBe(0);
  });
});

/** retire.support.next-read-family-4 reconciliation. The recorded handoff
 * ("Portal customer purchase scope 20->18; remaining need PMS/Workflow/
 * Identity contracts") predates the r29 customer-binding cutover and the
 * family-3 source-id-set contract. At this base: the portal customer
 * purchase scope is a zero-bind native fragment composed only inside the
 * 4/4/5-bind native customer-binding kinds; the POS/PMS source-id TS ports
 * are consumed only as bindings + structured denied flags and every id set
 * is read through a fixed-arity native kind; and the Identity service
 * probes plus the Workflow assertion guards are native kinds registered
 * at fixed arity in Rust; the TS bridge carries no arity mirror for any
 * of them. Support TS SELECT
 * tokens are at zero after R8W471 (see above). */
describe('support next-read-family-4 portal/PMS/Workflow/Identity contracts', () => {
  test('the portal customer purchase scope is the zero-bind native fragment inside the customer-binding kinds', () => {
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_PURCHASE: &str = "support_rd_ticket_portal_customer_purchase";');
    expect(registry).toContain('assert_eq!(SQL_TICKET_PORTAL_CUSTOMER_PURCHASE.matches(\'?\').count(), 0);');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING: &str = "support_rd_ticket_portal_customer_binding";');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING_PROD: &str =');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING_ENG: &str =');
    const bridge = src('native-support-read.ts');
    expect(bridge).not.toContain("'support_rd_ticket_portal_customer_binding': 4,");
    expect(bridge).not.toContain("'support_rd_ticket_portal_customer_binding_prod': 4,");
    expect(bridge).not.toContain("'support_rd_ticket_portal_customer_binding_eng': 5,");
    expect(bridge).not.toContain("'support_rd_ticket_portal_customer_purchase':");
    const customer = src('ticket-portal-customer.ts');
    expect(customer).toContain("scheduledFeaturePredicate('binding.company_id','support')");
    expect(customer).not.toContain('purchasedCapabilityPredicate');
    expect(customer).not.toContain('packageClockSql');
    expect(customer).not.toContain("nativeSupportReadFragment('support_rd_ticket_portal_customer_purchase'");
  });

  test('POS/PMS source-id contracts cross to Support as bindings plus denied flags only', () => {
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_POS_IDS: &str = "support_rd_ticket_source_pos_ids";');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_POS_IDS_ENFORCED: &str = "support_rd_ticket_source_pos_ids_enforced";');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_PMS_IDS: &str = "support_rd_ticket_source_pms_ids";');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_PMS_IDS_ENFORCED: &str = "support_rd_ticket_source_pms_ids_enforced";');
    const bridge = src('native-support-read.ts');
    expect(bridge).not.toContain("'support_rd_ticket_source_pos_ids': 8,");
    expect(bridge).not.toContain("'support_rd_ticket_source_pos_ids_enforced': 8,");
    expect(bridge).not.toContain("'support_rd_ticket_source_pms_ids': 13,");
    expect(bridge).not.toContain("'support_rd_ticket_source_pms_ids_enforced': 13,");
    const policy = src('ticket-source-read-policy.ts');
    expect(policy).toContain("'support_rd_ticket_source_pos_ids'");
    expect(policy).toContain("'support_rd_ticket_source_pos_ids_enforced'");
    expect(policy).toContain("'support_rd_ticket_source_pms_ids'");
    expect(policy).toContain("'support_rd_ticket_source_pms_ids_enforced'");
    // The cross-owner ports' SQL text is never executed or sniffed here:
    // only their structured denied flags gate the native reads, whose binds
    // are the ports' scalar bindings (fam7, R8W545).
    expect(policy).toContain('if (pos.denied) return [];');
    expect(policy).toContain('if (pms.denied) return [];');
    expect(policy).not.toContain("pos.sql === 'NULL'");
    expect(policy).not.toContain("pms.sql === 'NULL'");
    expect(policy).not.toContain("includes('WHERE FALSE')");
    expect(policy).toContain('nativeSupportReadAll<{ id: string }>(kind, pos.bindings, db)');
    expect(policy).toContain('nativeSupportReadAll<{ id: string }>(kind, pms.bindings, db)');
    expect(policy).not.toContain('.prepare(');
    expect(policy).not.toContain('.query(');
  });

  test('Identity probes and all five Workflow guards are native at fixed arity', () => {
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const GD_SERVICE_TEAM_AUTHORITY: &str = "support_gd_service_team_authority";');
    expect(registry).toContain('const GUARDS: &[NativeSupportGuard] = &[');
    for (const guard of [
      'GUARD_EVIDENCE_MANAGER',
      'GUARD_EVIDENCE_OWNER',
      'GUARD_TICKET_VERSION_ACCESS',
      'GUARD_ATTACHMENT_INCIDENT_VERSION',
    ]) expect(registry).toContain(`    ${guard},\n`);
    const bridge = src('native-support-read.ts');
    expect(bridge).not.toContain("'support_gd_service_team_authority': 5,");
    expect(bridge).not.toContain("'support_gd_evidence_manager': 8,");
    expect(bridge).not.toContain("'support_gd_evidence_owner': 8,");
    expect(bridge).not.toContain("'support_gd_ticket_version_access': 6,");
    expect(bridge).not.toContain("'support_gd_attachment_incident_version': 3,");
    expect(bridge).not.toContain("'support_rd_service_team_snapshot': 4,");
    expect(bridge).not.toContain("'support_rd_service_member': 4,");
    expect(bridge).not.toContain("'support_rd_company_member': 2,");
    expect(bridge).not.toContain("'support_rd_service_scope_company': 2,");
    expect(bridge).not.toContain("'support_rd_service_scope_branch': 2,");
    expect(bridge).not.toContain("'support_rd_service_scope_department': 3,");
    const access = src('service-access.ts');
    expect(access).toContain("nativeSupportReadAll('support_rd_service_member', [scope.company_id, userId, scope.branch_id, scope.department_id], db)");
    expect(access).toContain("nativeSupportReadAll('support_rd_company_member', [companyId, userId], db)");
    // Four Company scalars plus the snapshot compare: the 5-bind guard shape.
    expect(access).toContain("nativeSupportGuardPlan('support_gd_service_team_authority', [...args, row.snapshot])");
    expect(access).toContain("if (!row) throw new ApiError(503, 'SUPPORT_NATIVE_READ_UNAVAILABLE'");
  });

  test('Support TypeScript still executes no SQL below the recorded 18-token scope', () => {
    expect(totalSelects()).toBe(0);
    expect(totalSelects()).toBeLessThan(18);
  });
});

/** retire.support.next-read-family-5. Completed by the lead cutover: Files'
 * dead import is removed, the three projection sources and their package
 * exports are deleted. R8W471 since retired the bridge doc-comment
 * token, so no SELECT token remains. These pins prove the absence. */
describe('support next-read-family-5 projection retirement', () => {
  test('the tickets projection is deleted; no SELECT token remains', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/final-root-owner-projection-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/hospitality-owner-projection-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public/hospitality-owner-projection-sources.ts'))).toBe(false);
    // Zero tokens: no .ts file carries a SELECT token
    // (totalSelects() below also covers the bridge).
    for (const rel of readdirSync(srcRoot, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const name = String(rel).replaceAll('\\', '/');
      if (name === 'adapters/native-support-read.ts') continue;
      const text = readFileSync(resolve(srcRoot, name), 'utf8');
      expect(text, name).not.toContain('SELECT ');
      expect(text, name).not.toContain('FROM support_tickets');
    }
    expect(totalSelects()).toBe(0);
  });

  test('the former external consumer no longer imports the projection', () => {
    const files = readFileSync(
      resolve(__dirname, '../../../modules/files/server/src/adapters/customer-portal-files.ts'),
      'utf8',
    );
    expect(files).not.toContain('supportProjectionSources');
    expect(files).not.toContain('support_tickets');
    expect(files).not.toContain('.support_tickets');
    expect(files).toContain('RD_FILES_PORTAL_SHARED_PREVIEW_SOURCE');
    expect(files).toContain('RD_FILES_PORTAL_TARGET_SET');
    const pkg = readFileSync(
      resolve(__dirname, '../../../modules/support/server/package.json'),
      'utf8',
    );
    expect(pkg).not.toContain('"./adapters/final-root-owner-projection-sources"');
    expect(pkg).not.toContain('"./adapters/hospitality-owner-projection-sources"');
    expect(pkg).not.toContain('"./public/hospitality-owner-projection-sources"');
  });

  test('every literal kind used in Support sources is registered in Rust and absent from the TS bridge', () => {
    const bridge = src('native-support-read.ts');
    const mirrored = new Set(
      [...bridge.matchAll(/'(support_(?:rd|gd|lock)_[a-z0-9_]+)'/g)].map((m) => m[1]),
    );
    expect(mirrored.size).toBe(0);
    const registry = `${src('native_support_read_sql.rs')}\n${src('native_support_lock_sql.rs')}`;
    const used = new Set<string>();
    for (const rel of readdirSync(srcRoot, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const name = String(rel).replaceAll('\\', '/');
      if (name === 'adapters/native-support-read.ts') continue;
      const text = readFileSync(resolve(srcRoot, name), 'utf8');
      for (const m of text.matchAll(/nativeSupport\w+\(\s*'([^']+)'/g)) used.add(m[1]);
    }
    expect(used.size).toBeGreaterThan(0);
    for (const kind of used) {
      expect(registry, kind).toContain(kind);
      expect(bridge, kind).not.toContain(kind);
    }
  });
});
