import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { finalRootOwnerProjectionSources as identityAccessProjections } from '@erpx/identity-access-server/public/final-root-owner-projection-sources';

/** Inlined oracle: the retired assignment-access rendering; the native registry owns the SQL. */
const supportAssignmentAccessSql = (alias: string, pad: string, tail: string) =>
    `EXISTS(SELECT 1 FROM (${identityAccessProjections.assignments}) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=${alias}.company_id\n${pad}AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n${tail})`;

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (p: string) => readFileSync(resolve(srcRoot, p), 'utf8');
const ticketRead = src('adapters/support-ticket-read.ts');
const evidence = src('adapters/support-evidence.ts');
const registry = src('adapters/native_support_read_sql.rs');
const bridge = src('adapters/native-support-read.ts');

const access = supportAssignmentAccessSql('t', '   ', `   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)
   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))`);

/** Exact pre-r22 ticket guard assertion from HEAD. */
const beforeTicket = `EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=? AND t.version=? AND t.company_id=? AND ${access})`;

function guardCondition(name: string): string {
    const match = registry.match(new RegExp(`const GUARD_${name}: NativeSupportGuard = NativeSupportGuard \\{\\s*kind: [^,]+,\\s*condition: ("(?:[^"\\\\]|\\\\.)*"),`));
    if (!match) throw new Error(`missing GUARD_${name}`);
    return JSON.parse(match[1]!) as string;
}

describe('Support read-tail r22 ticket guard family', () => {
    test('the ticket guard is owner-planned and byte-identical', () => {
        expect(guardCondition('TICKET_VERSION_ACCESS')).toBe(beforeTicket);
        expect(registry).toContain('pub const GD_TICKET_VERSION_ACCESS: &str = "support_gd_ticket_version_access";');
        expect(registry).toContain('const GUARD_TICKET_VERSION_ACCESS: NativeSupportGuard = NativeSupportGuard {');
        expect(registry).toContain('bind_count: 6,');
        expect(bridge).not.toContain('SUPPORT_GD_TICKET_VERSION_ACCESS');
        expect(bridge).toContain("'support_gd_ticket_version_access': 6");
    });

    test('the caller hands the planned guard to the unchanged assertion writer', () => {
        expect(ticketRead).toContain("nativeSupportGuard('support_gd_ticket_version_access', key, step, [id, version, a.companyId, ...access.bindings], db)");
        expect(ticketRead).not.toContain('ticketGuardExistsSql');
        expect(ticketRead).not.toContain('EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=? AND t.version');
        expect(evidence).toContain("nativeSupportGuard(manager ? 'support_gd_evidence_manager' : 'support_gd_evidence_owner'");
        expect(evidence).not.toContain('ticketGuardExistsSql');
        expect(existsSync(resolve(srcRoot, 'adapters/ticket-guard-sources.ts'))).toBe(false);
    });

    test('keeps the earlier helpers and the lock/purchase/native kinds intact', () => {
        expect(src('adapters/service-access.ts')).toContain('support_rd_service_team_snapshot');
        expect(src('adapters/service-access.ts')).toContain('support_rd_service_scope_company');
        expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
        expect(src('adapters/native_support_read_sql.rs')).toContain('support_rd_ticket_portal_decision_replay');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";');
        expect(src('adapters/support-incidents.ts')).not.toContain('read_incident_workspace');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_INCIDENT_WORKSPACE: &str = "support_rd_incident_workspace";');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_incident_workspace(');
        expect(ticketRead).not.toContain('ticketEligibilitySelect');
        expect(evidence).toContain('support_rd_evidence_eligibility');
        expect(ticketRead).toContain("nativeSupportLock('support_lock_ticket_source_row'");
        expect(ticketRead).toContain('await runtime.requirePurchase("support.tickets")');
        expect(evidence).not.toContain('supportEvidence(');
        expect(readFileSync(resolve(srcRoot, '../../../../platform/composition/src/support_ticket_read.rs'), 'utf8')).toContain('"support.evidence"');
        expect(evidence).toContain('nativeSupportReadRuntime');
        expect(evidence).not.toMatch(/LOCK TABLE/);
    });

    test('retirement:ts-statements is 2 with only the bridge doc tokens remaining, below the r22 BEFORE=57 baseline', () => {
        let total = 0;
        const walk = (dir: string) => {
            for (const entry of readdirSync(dir, { withFileTypes: true })) {
                const path = resolve(dir, entry.name);
                if (entry.isDirectory()) walk(path);
                else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
            }
        };
        walk(srcRoot);
        // Bare SELECT tokens: the bridge doc word plus the
        // SUPPORT_EVENT_HISTORY_SELECTOR_INVALID identifier in
        // native-support-read.ts (family-5 cutover retired the rest).
        expect(total).toBe(2);
        expect(total).toBeLessThan(57);
    });
});
