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
