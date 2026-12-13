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
const incidents = src('adapters/support-incidents.ts');
const registry = src('adapters/native_support_read_sql.rs');
const bridge = src('adapters/native-support-read.ts');

const scope = 't.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?)';
const access = supportAssignmentAccessSql('t', '  ', `  AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)`);

/** Exact retired TypeScript workspace literals from HEAD. */
const beforeIncidents = `SELECT t.* FROM support_incidents t WHERE ${scope} AND ${access} ORDER BY t.updated_at DESC,t.id LIMIT 200`;
const beforeTickets = `SELECT t.id,t.title,t.version,t.status FROM support_tickets t WHERE ${scope} AND t.source_kind='sales_order' ORDER BY t.updated_at DESC,t.id LIMIT 200`;

function rustLiteral(name: string): string {
    const match = registry.match(new RegExp(`const SQL_${name}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`));
    if (!match) throw new Error(`missing SQL_${name}`);
    return JSON.parse(match[1]!) as string;
}

describe('Support read-tail r21 workspace list family', () => {
    test('both workspace list reads are native and byte-identical', () => {
        expect(rustLiteral('INCIDENT_WORKSPACE')).toBe(beforeIncidents);
        expect(rustLiteral('SALES_TICKET_WORKSPACE')).toBe(beforeTickets);
        expect(registry).toContain('pub const RD_INCIDENT_WORKSPACE: &str = "support_rd_incident_workspace";');
        expect(registry).toContain('pub const RD_SALES_TICKET_WORKSPACE: &str = "support_rd_sales_ticket_workspace";');
        expect(registry).toContain('(RD_INCIDENT_WORKSPACE, SQL_INCIDENT_WORKSPACE, 8usize)');
        expect(registry).toContain('RD_SALES_TICKET_WORKSPACE,\n                SQL_SALES_TICKET_WORKSPACE,\n                5usize,');
    });

    test('the bridge carries fixed arity and the callers keep the exact bind order', () => {
        expect(bridge).not.toContain('SUPPORT_RD_INCIDENT_WORKSPACE');
        expect(bridge).not.toContain('SUPPORT_RD_SALES_TICKET_WORKSPACE');
        expect(bridge).toContain("'support_rd_incident_workspace': 8");
        expect(bridge).toContain("'support_rd_sales_ticket_workspace': 5");
        expect(incidents).not.toContain('incidentWorkspace');
        expect(incidents).not.toContain('support_rd_incident_workspace');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_incident_workspace(');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_incident_workspace_tickets(');
        expect(incidents).not.toContain('scopedWorkspaceListSql');
        expect(incidents).not.toContain('readTailR43ColumnsFromSql');
        expect(incidents).not.toMatch(/SELECT t\.\* FROM support_incidents|SELECT t\.id,t\.title/);
    });

    test('keeps the earlier helpers and the lock/purchase/native kinds intact', () => {
        expect(src('adapters/service-access.ts')).toContain('support_rd_service_team_snapshot');
        expect(src('adapters/service-access.ts')).toContain('support_rd_service_scope_department');
        expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
        expect(src('adapters/native_support_read_sql.rs')).toContain('support_rd_ticket_portal_decision_replay');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";');
        expect(incidents).not.toContain('incidentWorkspace');
        expect(incidents).not.toContain('incidentDetail');
        expect(incidents).toContain('await runtime.purchase("support.incidents")');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_INCIDENT_TICKET_LINKS: &str = "support_rd_incident_ticket_links";');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_incident_links(');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_incident_history(');
        expect(incidents).not.toContain('SUPPORT_RD_INCIDENT_EVENT_HISTORY');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_INCIDENT_TICKET_CANDIDATES: &str = "support_rd_incident_ticket_candidates";');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_incident_candidates(');
        expect(incidents).not.toMatch(/LOCK TABLE|FOR SHARE/);
    });

    test('retirement:ts-statements is 2 with only the bridge doc tokens remaining, below the r21 BEFORE=58 baseline', () => {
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
        expect(total).toBeLessThan(58);
    });
});
