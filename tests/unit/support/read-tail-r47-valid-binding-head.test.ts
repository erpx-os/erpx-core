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
    expect(registry).toContain('tail_bind_counts: &[1, 4, 9]');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_BINDING: &str = "support_rd_ticket_portal_binding";');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_WORKSPACE: &str = "support_rd_ticket_portal_workspace";');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING: &str = "support_rd_ticket_portal_customer_binding";');
    expect(registry).toContain('assert_eq!(FRAGMENTS.len(), 2);');
    expect(registry).toContain('assert_eq!(STATEMENTS.len(), 72);');
    const customer = src('ticket-portal-customer.ts');
    expect(customer).toContain('support_rd_ticket_portal_customer_binding');
    expect(customer).not.toContain('portalValidBindingRead');
  });

  test('locks and the fragment transport stay native', () => {
    const bridge = src('native-support-read.ts');
    expect(bridge).toContain('support_rd_ticket_portal_valid_bindings');
    expect(bridge).toContain('support_lock_ticket_portal_unit');
    expect(bridge).toContain('support_lock_ticket_portal_company');
    expect(bridge).not.toContain('SUPPORT_RD_TICKET_WORK');
    expect(bridge).not.toContain('SUPPORT_RD_INCIDENT_WORK');
    const ticket = src('support-ticket-read.ts');
    expect(ticket).toContain("nativeSupportLock('support_lock_ticket_source_row'");
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r44-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r45-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
  });

  test('retirement:ts-statements drops to 2 (cross-module projection + doc comment)', () => {
    // Remaining SELECT tokens: supportTicketsProjection (embedded by other
    // modules via hospitalityOwnerProjectionSources) and one doc comment in
    // native-support-read.ts. The r43 renderer token is retired.
    expect(totalSelects()).toBe(2);
    expect(totalSelects()).toBeLessThan(24);
  });
});

/** retire.support.next-read-family-3 verification: the recorded blocker
 * ("EvidenceSelect 25->24; next needs bind-shape/source-id-set contract
 * change") has landed. The executive ticket-evidence and metric kinds
 * consume POS/asset/PMS source-id sets as JSON-array binds
 * (`jsonb_array_elements_text(?::jsonb)`) in the native registry, the POS/PMS
 * source-id reads are fixed-arity native kinds, and no Support TypeScript
 * source prepares or queries SQL. The two remaining SELECT tokens are the
 * retained cross-module projection and one doc comment (see above). */
describe('support next-read-family-3 source-id-set contract', () => {
  test('the bind-shape/source-id-set contract is native and fixed-arity', () => {
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const RD_EXEC_TICKET_EVIDENCE_SEARCH_OPEN: &str = "support_rd_exec_ticket_evidence_search_open";');
    expect(registry).toContain('pub const RD_EXEC_TICKET_METRIC: &str = "support_rd_exec_ticket_metric";');
    expect(registry).toContain('jsonb_array_elements_text(?::jsonb)');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_POS_IDS_ENFORCED: &str = "support_rd_ticket_source_pos_ids_enforced";');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_PMS_IDS_ENFORCED: &str = "support_rd_ticket_source_pms_ids_enforced";');
    const bridge = src('native-support-read.ts');
    expect(bridge).toContain("'support_rd_exec_ticket_metric': 16,");
    expect(bridge).toContain("'support_rd_exec_ticket_evidence_search_open': 18,");
    expect(bridge).toContain("'support_rd_exec_ticket_evidence_search_overdue': 18,");
    expect(bridge).toContain("'support_rd_exec_ticket_evidence_read_open': 12,");
    expect(bridge).toContain("'support_rd_exec_ticket_evidence_read_overdue': 12,");
    const policy = src('ticket-source-read-policy.ts');
    expect(policy).toContain("'support_rd_ticket_source_pos_ids_enforced'");
    expect(policy).toContain("'support_rd_ticket_source_pms_ids_enforced'");
    expect(policy).not.toContain("map(() => '?')");
  });

  test('executed TypeScript SQL in Support is zero; only the two named SELECT tokens remain', () => {
    const filesWithSelect: string[] = [];
    for (const rel of readdirSync(srcRoot, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const text = readFileSync(resolve(srcRoot, String(rel)), 'utf8');
      const name = String(rel).replaceAll('\\', '/');
      expect(text, name).not.toContain('.prepare(');
      expect(text, name).not.toContain('.query(');
      if (text.includes('SELECT ')) filesWithSelect.push(name);
    }
    expect(filesWithSelect.sort()).toEqual([
      'adapters/final-root-owner-projection-sources.ts',
      'adapters/native-support-read.ts',
    ]);
    expect(totalSelects()).toBe(2);
  });
});

/** retire.support.next-read-family-4 reconciliation. The recorded handoff
 * ("Portal customer purchase scope 20->18; remaining need PMS/Workflow/
 * Identity contracts") predates the r29 customer-binding cutover and the
 * family-3 source-id-set contract. At this base: the portal customer
 * purchase scope is a zero-bind native fragment composed only inside the
 * 4/4/5-bind native customer-binding kinds; the POS/PMS source-id TS ports
 * are consumed only as bindings + denied-shape sentinels and every id set
 * is read through a fixed-arity native kind; and the Identity service
 * probes plus the Workflow assertion guards are native kinds whose TS
 * bridge mirrors now cover all five registered guards (the service-team
 * authority guard bind entry landed with this family). Support TS SELECT
 * tokens stay at the two named residuals pinned above. */
describe('support next-read-family-4 portal/PMS/Workflow/Identity contracts', () => {
  test('the portal customer purchase scope is the zero-bind native fragment inside the customer-binding kinds', () => {
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_PURCHASE: &str = "support_rd_ticket_portal_customer_purchase";');
    expect(registry).toContain('tail_bind_counts: &[0]');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING: &str = "support_rd_ticket_portal_customer_binding";');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING_PROD: &str =');
    expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING_ENG: &str =');
    const bridge = src('native-support-read.ts');
    expect(bridge).toContain("'support_rd_ticket_portal_customer_binding': 4,");
    expect(bridge).toContain("'support_rd_ticket_portal_customer_binding_prod': 4,");
    expect(bridge).toContain("'support_rd_ticket_portal_customer_binding_eng': 5,");
    expect(bridge).not.toContain("'support_rd_ticket_portal_customer_purchase':");
    const customer = src('ticket-portal-customer.ts');
    expect(customer).toContain("scheduledFeaturePredicate('binding.company_id','support')");
    expect(customer).not.toContain('purchasedCapabilityPredicate');
    expect(customer).not.toContain('packageClockSql');
    expect(customer).not.toContain("nativeSupportReadFragment('support_rd_ticket_portal_customer_purchase'");
  });

  test('POS/PMS source-id contracts cross to Support as bindings plus sentinels only', () => {
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_POS_IDS: &str = "support_rd_ticket_source_pos_ids";');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_POS_IDS_ENFORCED: &str = "support_rd_ticket_source_pos_ids_enforced";');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_PMS_IDS: &str = "support_rd_ticket_source_pms_ids";');
    expect(registry).toContain('pub const RD_TICKET_SOURCE_PMS_IDS_ENFORCED: &str = "support_rd_ticket_source_pms_ids_enforced";');
    const bridge = src('native-support-read.ts');
    expect(bridge).toContain("'support_rd_ticket_source_pos_ids': 8,");
    expect(bridge).toContain("'support_rd_ticket_source_pos_ids_enforced': 8,");
    expect(bridge).toContain("'support_rd_ticket_source_pms_ids': 13,");
    expect(bridge).toContain("'support_rd_ticket_source_pms_ids_enforced': 13,");
    const policy = src('ticket-source-read-policy.ts');
    expect(policy).toContain("'support_rd_ticket_source_pos_ids'");
    expect(policy).toContain("'support_rd_ticket_source_pos_ids_enforced'");
    expect(policy).toContain("'support_rd_ticket_source_pms_ids'");
    expect(policy).toContain("'support_rd_ticket_source_pms_ids_enforced'");
    // The cross-owner ports' SQL text is never executed here: only the
    // denied-shape sentinels gate the native reads, whose binds are the
    // ports' scalar bindings.
    expect(policy).toContain("pos.sql === 'NULL'");
    expect(policy).toContain("pms.sql === 'NULL'");
    expect(policy).toContain('nativeSupportReadAll<{ id: string }>(kind, pos.bindings, db)');
    expect(policy).toContain('nativeSupportReadAll<{ id: string }>(kind, pms.bindings, db)');
    expect(policy).not.toContain('.prepare(');
    expect(policy).not.toContain('.query(');
  });

  test('Identity probes and all five Workflow guards are mirrored at fixed arity', () => {
    const registry = src('native_support_read_sql.rs');
    expect(registry).toContain('pub const GD_SERVICE_TEAM_AUTHORITY: &str = "support_gd_service_team_authority";');
    expect(registry).toContain('const GUARDS: &[NativeSupportGuard] = &[');
    const bridge = src('native-support-read.ts');
    expect(bridge).toContain("'support_gd_service_team_authority': 5,");
    expect(bridge).toContain("'support_gd_evidence_manager': 8,");
    expect(bridge).toContain("'support_gd_evidence_owner': 8,");
    expect(bridge).toContain("'support_gd_ticket_version_access': 6,");
    expect(bridge).toContain("'support_gd_attachment_incident_version': 3,");
    expect(bridge).toContain("'support_rd_service_team_snapshot': 4,");
    expect(bridge).toContain("'support_rd_service_member': 4,");
    expect(bridge).toContain("'support_rd_company_member': 2,");
    expect(bridge).toContain("'support_rd_service_scope_company': 2,");
    expect(bridge).toContain("'support_rd_service_scope_branch': 2,");
    expect(bridge).toContain("'support_rd_service_scope_department': 3,");
    const access = src('service-access.ts');
    expect(access).toContain("nativeSupportReadAll('support_rd_service_member', [scope.company_id, userId, scope.branch_id, scope.department_id], db)");
    expect(access).toContain("nativeSupportReadAll('support_rd_company_member', [companyId, userId], db)");
    // Four Company scalars plus the snapshot compare: the 5-bind guard shape.
    expect(access).toContain("nativeSupportGuardPlan('support_gd_service_team_authority', [...args, row.snapshot])");
    expect(access).toContain("if (!row) throw new ApiError(503, 'SUPPORT_NATIVE_READ_UNAVAILABLE'");
  });

  test('Support TypeScript still executes no SQL below the recorded 18-token scope', () => {
    expect(totalSelects()).toBe(2);
    expect(totalSelects()).toBeLessThan(18);
  });
});

/** retire.support.next-read-family-5. Reconciliation of the recorded 18-token
 * scope at this base: every Support-local executable fragment is already a
 * native kind (families 1-4 above). The two remaining SELECT tokens are the
 * cross-module `supportTicketsProjection` string and one doc comment in the
 * bridge. The projection's only live-tree consumer is Files'
 * `customer-portal-files.ts`, where the import is dead (the portal reads run
 * through native `RD_FILES_PORTAL_*` kinds), so the token cannot be cut from
 * inside the Support allowlist: deletion needs the Files import removal and
 * the Support package-export removal (lead anchors in the OCW959 report).
 * These pins byte-pin the retained statement, prove the zero-execution
 * caller, and trip when the lead cutover lands. */
describe('support next-read-family-5 cross-owner projection contract', () => {
  test('the sole executable SELECT token is the byte-pinned tickets projection', () => {
    const finalRoot = src('final-root-owner-projection-sources.ts');
    const match = finalRoot.match(/supportTicketsProjection = "((?:\\.|[^"\\])*)"/);
    expect(match).not.toBeNull();
    const sql = match![1].replaceAll('\\"', '"');
    const columns = [
      'id', 'company_id', 'branch_id', 'department_id', 'order_id', 'customer_id',
      'title', 'issue', 'owner_id', 'due_date', 'status', 'blocked_reason',
      'resolution', 'resolved_by', 'resolved_at', 'confirmation_note_id',
      'confirmation_note_version', 'version', 'created_by', 'created_at',
      'updated_at', 'sla_policy_id', 'sla_policy_version', 'sla_clock_json',
      'source_kind', 'confirmed_by', 'confirmed_at', 'confirmation_reason',
      'source_record_json',
    ];
    expect(sql).toBe(`SELECT ${columns.map((c) => `"${c}"`).join(',')} FROM support_tickets`);
    expect(sql).not.toContain(';');
    const hospitality = src('hospitality-owner-projection-sources.ts');
    expect(hospitality).toContain('support_tickets: supportTicketsProjection,');
    // Exactly one executable token: every other .ts file (the bridge's doc
    // comment aside) carries no SELECT at all.
    for (const rel of readdirSync(srcRoot, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const name = String(rel).replaceAll('\\', '/');
      if (name === 'adapters/final-root-owner-projection-sources.ts') continue;
      if (name === 'adapters/native-support-read.ts') continue;
      const text = readFileSync(resolve(srcRoot, name), 'utf8');
      expect(text, name).not.toContain('SELECT ');
      expect(text, name).not.toContain('FROM support_tickets');
    }
    expect(totalSelects()).toBe(2);
  });

  test('the sole external consumer imports the projection but never executes it', () => {
    const files = readFileSync(
      resolve(__dirname, '../../../modules/files/server/src/adapters/customer-portal-files.ts'),
      'utf8',
    );
    // Dead import only: the identifier occurs once (the import line), the
    // support_tickets relation/key is never projected, and every portal read
    // executes a native Files kind instead.
    expect(files.match(/supportProjectionSources/g)?.length).toBe(1);
    expect(files).not.toContain('support_tickets');
    expect(files).not.toContain('.support_tickets');
    expect(files).toContain('RD_FILES_PORTAL_SHARED_PREVIEW_SOURCE');
    expect(files).toContain('RD_FILES_PORTAL_TARGET_SET');
    const pub = readFileSync(
      resolve(srcRoot, 'public/hospitality-owner-projection-sources.ts'),
      'utf8',
    );
    expect(pub).toContain('hospitalityOwnerProjectionSources');
    // Tripwire: lead removes these exports with the Files import, then flips
    // this family-5 describe to absence pins and deletes the TS sources.
    const pkg = readFileSync(
      resolve(__dirname, '../../../modules/support/server/package.json'),
      'utf8',
    );
    expect(pkg).toContain('"./adapters/final-root-owner-projection-sources"');
    expect(pkg).toContain('"./adapters/hospitality-owner-projection-sources"');
    expect(pkg).toContain('"./public/hospitality-owner-projection-sources"');
  });

  test('every literal bridge kind used in Support sources is mirrored in the TS bridge', () => {
    const bridge = src('native-support-read.ts');
    const mirrored = new Set(
      [...bridge.matchAll(/'(support_(?:rd|gd|lock)_[a-z0-9_]+)'/g)].map((m) => m[1]),
    );
    expect(mirrored.size).toBeGreaterThanOrEqual(70);
    const used = new Set<string>();
    for (const rel of readdirSync(srcRoot, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const name = String(rel).replaceAll('\\', '/');
      if (name === 'adapters/native-support-read.ts') continue;
      const text = readFileSync(resolve(srcRoot, name), 'utf8');
      for (const m of text.matchAll(/nativeSupport\w+\(\s*'([^']+)'/g)) used.add(m[1]);
    }
    expect(used.size).toBeGreaterThan(0);
    for (const kind of used) expect(mirrored.has(kind), kind).toBe(true);
  });
});
