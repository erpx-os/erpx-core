import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (p: string) => readFileSync(resolve(srcRoot, p), 'utf8');
const sla = src('adapters/support-sla.ts');
const support = src('adapters/support.ts');
const bridge = src('adapters/native-support-read.ts');
const registry = src('adapters/native_support_read_sql.rs');

/** Exact r26 BEFORE=52 policy literals, now planned byte-for-byte in Rust. */
const beforePolicy = 'SELECT * FROM support_sla_policies WHERE id=? AND company_id=?';
const beforeApproved = "SELECT id,name,version FROM support_sla_policies WHERE company_id=? AND status='approved' ORDER BY name";

const config = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:3997',
    timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company' }],
});
const ok = (sql: string, values: unknown[]) =>
    new Response(JSON.stringify({ data: { statements: [{ sql, values }] } }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
    });

describe('Support SLA policy native read port (r28)', () => {
    test('the point read now uses the mounted native route; the approved read keeps its native kind', () => {
        expect(registry).toContain(`"${beforePolicy}"`);
        expect(registry).toContain(`"${beforeApproved}"`);
        expect(bridge).not.toContain("SUPPORT_RD_SLA_POLICY_POINT = 'support_rd_sla_policy_point'");
        expect(bridge).not.toContain('SUPPORT_RD_SLA_POLICY_APPROVED');
        expect(bridge).not.toContain('[SUPPORT_RD_SLA_POLICY_POINT]: 2');
        expect(bridge).not.toContain("'support_rd_sla_policy_approved': 1");
        expect(sla).toContain('/support/sla/policies');
    });

    test('both call sites route through native transports and no SQL helper remains', () => {
        expect(sla).toContain('ERPX_NATIVE_SUPPORT_READ_CONFIG');
        expect(sla).not.toContain('SUPPORT_RD_SLA_POLICY_POINT');
        expect(sla).not.toContain('supportPolicySelect');
        expect(support).not.toContain('supportDetail');
        expect(registry).toContain('pub const RD_SLA_POLICY_APPROVED: &str = "support_rd_sla_policy_approved";');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_sla_policies(');
        expect(support).not.toContain('supportPolicySelect');
        expect(() => src('adapters/support-policy-read-sources.ts')).toThrow();
        expect(sla).not.toContain(beforePolicy);
        expect(support).not.toContain(beforeApproved);
    });

    test('keeps locks, purchases, native readers and prior dedupe families intact', () => {
        expect(sla).toContain('NATIVE_SUPPORT_SLA_POLICY_READ_UNAVAILABLE');
        expect(support).not.toContain('supportDetail');
        expect(readFileSync(resolve(srcRoot, '../../../../platform/composition/src/support_ticket_read.rs'), 'utf8')).toContain('"support.tickets"');
        expect(src('adapters/support-ticket-read.ts')).toContain("nativeSupportLock('support_lock_ticket_source_row'");
        expect(src('adapters/native_support_read_sql.rs')).toContain('LOCK TABLE support_tickets,support_ticket_events IN SHARE ROW EXCLUSIVE MODE NOWAIT');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('pub const LOCK_TICKET_PORTAL_COMPANY: &str = "support_lock_ticket_portal_company";');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('pub const LOCK_TICKET_PORTAL_UNIT: &str = "support_lock_ticket_portal_unit";');
        expect(src('adapters/service-access.ts')).not.toContain('activeAssignmentSql');
        expect(src('adapters/native_support_read_sql.rs')).toContain('support_rd_ticket_portal_decision_replay');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";');
        expect(src('adapters/support-incidents.ts')).not.toContain('read_incident_workspace');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_INCIDENT_WORKSPACE: &str = "support_rd_incident_workspace";');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_incident_workspace(');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const GD_TICKET_VERSION_ACCESS');
        expect(src('adapters/support-ticket-read.ts')).not.toContain('ticketEligibilitySelect');
        expect(src('adapters/support-evidence.ts')).toContain('support_rd_evidence_eligibility');
        expect(readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/evidence.ts'), 'utf8')).toContain('support_rd_exec_incident_evidence_search');
        expect(() => src('adapters/actor-scope-read-sql.ts')).toThrow();
    });

    test('bridge still plans the retained approved policy read on the caller unit', async () => {
        const batch = vi.fn(async () => [{ results: [{ id: 'policy-1' }], success: true, meta: { changes: 0, duration: 0 } }]);
        const db = { prepare: vi.fn(() => ({ bind: vi.fn() })), batch } as unknown as SqlDatabase;
        process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG = config;
        const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => ok(beforeApproved, ['company']));
        try {
            const { nativeSupportReadAll } =
                await import('@erpx/support-server/adapters/native-support-read');
            await expect(nativeSupportReadAll('support_rd_sla_policy_approved', ['company'], db)
                .then((result: { results: unknown[] }) => result.results)).resolves.toEqual([{ id: 'policy-1' }]);
            expect(JSON.parse(String(fetchMock.mock.calls[0]![1]!.body))).toMatchObject({
                kind: 'support_rd_sla_policy_approved',
                values: ['company'],
            });
        } finally {
            fetchMock.mockRestore();
            delete process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG;
        }
    });

    test('retirement:ts-statements is 0 after the R8W471 bridge token retirement, below the r28 BEFORE=52 baseline', () => {
        let total = 0;
        const walk = (dir: string) => {
            for (const entry of readdirSync(dir, { withFileTypes: true })) {
                const path = resolve(dir, entry.name);
                if (entry.isDirectory()) walk(path);
                else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
            }
        };
        walk(srcRoot);
        // R8W471 retired both bridge tokens (doc word and the
        // SUPPORT_EVENT_HISTORY_RECORD_INVALID identifier); none remain.
        expect(total).toBe(0);
        expect(total).toBeLessThanOrEqual(20);
        expect(total).toBeLessThan(50);
    });
});
