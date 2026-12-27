import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

const { reads } = vi.hoisted(() => ({ reads: [] as { kind: string; values: readonly unknown[] }[] }));

vi.mock('server-only', () => ({}));
vi.mock('@erpx/support-server/adapters/command-runtime', () => ({
    nativeSupportRuntime: () => ({ purchase: async () => ({ history: true }), requirePurchase: async () => ({ history: true }) }),
}));
vi.mock('@erpx/support-server/adapters/ticket-source-read-policy', () => ({
    supportTicketSourceIdSets: async () => ({ posSale: ['pos-1'], asset: ['asset-1'], pmsRecord: ['pms-1'] }),
}));
vi.mock('@erpx/support-server/adapters/native-support-read', async (importOriginal) => {
    const original = await importOriginal<typeof import('../../../modules/support/server/src/adapters/native-support-read')>();
    return {
        ...original,
        nativeSupportReadAll: async (kind: string, values: readonly unknown[]) => {
            reads.push({ kind, values });
            return { results: [], success: true, meta: { changes: 0, duration: 0 } };
        },
    };
});

import { finalRootOwnerProjectionSources as identityAccessProjections } from '@erpx/identity-access-server/public/final-root-owner-projection-sources';

/** Inlined oracles: the retired assignment-access renderings; the native registry owns the SQL. */
const supportAssignmentAccessSql = (alias: string, pad: string, tail: string) =>
    `EXISTS(SELECT 1 FROM (${identityAccessProjections.assignments}) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=${alias}.company_id\n${pad}AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n${tail})`;

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (p: string) => readFileSync(resolve(srcRoot, p), 'utf8');
const evidence = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/evidence.ts'), 'utf8');
const registry = src('adapters/native_support_read_sql.rs');
const rustLiteral = (name: string): string => {
    const match = registry.match(new RegExp(`const SQL_${name}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`));
    if (!match) throw new Error(`missing SQL_${name}`);
    return JSON.parse(match[1]!) as string;
};
const actor = {
    companyId: 'company', branchId: 'branch', departmentId: 'department',
    assignmentId: 'assignment', role: 'support.read', userId: 'user',
} as never;


describe('Support read-tail r24 evidence projection family', () => {
    test('authors no TypeScript evidence SQL', () => {
        expect(evidence).not.toContain('evidenceSelect');
        expect(evidence).not.toContain('readTailR43ColumnsFromSql');
        expect(evidence).not.toContain('supportTicketStatePredicate');
        expect(evidence).toContain('nativeSupportReadAll');
    });

    test('runtime consumer dispatches incident search with NULL-safe query and cursor binds', () => {
        expect(evidence).toContain('support_rd_exec_incident_evidence_search');
        expect(evidence).toContain('nativeSupportRuntime(actor, db).purchase("support.incidents")');
        expect(evidence).toContain('...supportEvidenceScope(actor), actor.assignmentId, actor.userId, actor.role, optional(input.query), optional(input.query), ...supportEvidenceCursorValues(cursor), input.limit + 1');
        expect(evidence).toContain('value || null');
    });

    test('runtime consumer selects one closed kind per ticket search variant', () => {
        expect(evidence).toContain('"support_rd_exec_ticket_evidence_search_overdue" : "support_rd_exec_ticket_evidence_search_open"');
        expect(evidence).toContain('JSON.stringify(source.posSale), JSON.stringify(source.asset), JSON.stringify(source.pmsRecord)');
        expect(evidence.split('supportTicketSourceIdSets(actor, db, headers)')).toHaveLength(3);
    });

    test('runtime consumer selects the native by-id read kind and preserves bind order', () => {
        expect(evidence).toContain('"support_rd_exec_ticket_evidence_read_overdue" : "support_rd_exec_ticket_evidence_read_open"');
        expect(evidence).toContain('[id, ...supportEvidenceScope(actor), actor.assignmentId, actor.userId, actor.role, JSON.stringify(source.posSale), JSON.stringify(source.asset), JSON.stringify(source.pmsRecord)]');
    });

    test('the native registry carries the byte-identical policies and parameterized tails', () => {
        const ticketPolicy = supportAssignmentAccessSql('t', '   ', `   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)
   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))`);
        const incidentPolicy = supportAssignmentAccessSql('t', '  ', `  AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)`);
        const sourcePolicy = rustLiteral('SOURCE_READ_POLICY_T');
        expect(rustLiteral('EXEC_INCIDENT_EVIDENCE_SEARCH')).toContain(incidentPolicy);
        for (const name of ['EXEC_TICKET_EVIDENCE_SEARCH_OPEN', 'EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE', 'EXEC_TICKET_EVIDENCE_READ_OPEN', 'EXEC_TICKET_EVIDENCE_READ_OVERDUE']) {
            expect(rustLiteral(name), name).toContain(ticketPolicy);
            expect(rustLiteral(name), name).toContain(sourcePolicy);
        }
        expect(rustLiteral('EXEC_TICKET_EVIDENCE_SEARCH_OPEN')).toContain("(?::text IS NULL OR position(lower(?) in lower(concat_ws(' ',t.id,t.title,t.status,t.due_date)))>0)");
        expect(rustLiteral('EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE')).toContain("t.sla_clock_json->>'state'='running' AND CASE");
        expect(rustLiteral('EXEC_INCIDENT_EVIDENCE_SEARCH')).toContain("(?::bigint IS NULL OR (t.updated_at<? OR (t.updated_at=? AND t.id>?)))");

        const ticketColumns = (overdue: boolean) =>
            `t.id,t.title,t.status,t.due_date,t.updated_at,t.version${overdue ? ",t.sla_clock_json->>'state' sla_state,t.sla_clock_json->>'dueAt' sla_due_at" : ''}`;
        const state = (overdue: boolean) => `t.status NOT IN ('closed','cancelled')${overdue ? ` AND t.sla_clock_json->>'state'='running' AND CASE
    WHEN t.sla_clock_json->>'dueAt' ~ '^[0-9]+$'
      THEN (t.sla_clock_json->>'dueAt')::numeric < floor(extract(epoch FROM clock_timestamp())*1000)::numeric
    ELSE FALSE END` : ''}`;
        const readSql = (overdue: boolean) =>
            `SELECT ${ticketColumns(overdue)}\n    FROM support_tickets t WHERE t.id=? AND t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND ${ticketPolicy} AND ${sourcePolicy} AND ${state(overdue)} LIMIT 1`;
        expect(rustLiteral('EXEC_TICKET_EVIDENCE_READ_OPEN')).toBe(readSql(false));
        expect(rustLiteral('EXEC_TICKET_EVIDENCE_READ_OVERDUE')).toBe(readSql(true));
    });

    test('keeps locks, purchases and prior dedupe families intact', () => {
        expect(src('adapters/service-access.ts')).not.toContain('activeAssignmentSql');
        expect(src('adapters/native_support_read_sql.rs')).toContain('support_rd_ticket_portal_decision_replay');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";');
        expect(src('adapters/support-incidents.ts')).not.toContain('read_incident_workspace');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_INCIDENT_WORKSPACE: &str = "support_rd_incident_workspace";');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_incident_workspace(');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const GD_TICKET_VERSION_ACCESS');
        expect(src('adapters/support-ticket-read.ts')).not.toContain('ticketEligibilitySelect');
        expect(src('adapters/support-evidence.ts')).toContain('nativeSupportGuard');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('pub const LOCK_TICKET_PORTAL_UNIT: &str = "support_lock_ticket_portal_unit";');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('LOCK TABLE support_tickets,support_ticket_events,support_ticket_portal_bindings');
    });

    test('retirement:ts-statements is 0 after the R8W471 bridge token retirement', () => {
        let total = 0;
        for (const rel of readdirSync(srcRoot, { recursive: true })) {
            if (!String(rel).endsWith('.ts')) continue;
            total += readFileSync(resolve(srcRoot, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
        }
        // R8W471 retired the bridge doc-comment token; none remain.
        expect(total).toBe(0);
        expect(total).toBeLessThan(55);
    });
});
