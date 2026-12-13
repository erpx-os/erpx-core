import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

const { calls } = vi.hoisted(() => ({
    calls: [] as Array<{ kind: string; values: readonly unknown[] }>,
}));

vi.mock('server-only', () => ({}));
vi.mock('@erpx/support-server/adapters/native-support-read', async (importOriginal) => {
    const original = await importOriginal<typeof import('../../../modules/support/server/src/adapters/native-support-read')>();
    return {
        ...original,
        nativeSupportReadAll: async (kind: string, values: readonly unknown[]) => {
            calls.push({ kind, values });
            return { results: [{ ok: 1 }], success: true, meta: { changes: 0, duration: 0 } };
        },
    };
});

import { serviceMember, companyMember } from '../../../modules/support/server/src/adapters/service-access';
import { finalRootOwnerProjectionSources } from '@erpx/identity-access-server/public/final-root-owner-projection-sources';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (p: string) => readFileSync(resolve(srcRoot, p), 'utf8');
const access = src('adapters/service-access.ts');
const registry = src('adapters/native_support_read_sql.rs');
const bridge = src('adapters/native-support-read.ts');
const assignments = finalRootOwnerProjectionSources.assignments;

/** Exact pre-r23 (r23 BEFORE=56) prepared reads from HEAD. The native registry
 * now carries both byte-identical literals; the TypeScript renderer is gone. */
const beforeMember = `SELECT 1 WHERE EXISTS(SELECT 1 FROM (${assignments}) a WHERE a.company_id=? AND a.user_id=?
 AND a.revoked_at IS NULL AND a.valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?)))`;
const beforeCompany = `SELECT 1 FROM (${assignments}) assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) LIMIT 1`;

/** Decode the Rust `&str` literal that the command-plan registry serves. */
function rustLiteral(name: string): string {
    const start = registry.indexOf(`const ${name}: &str =`);
    expect(start).toBeGreaterThan(-1);
    const open = registry.indexOf('"', start);
    const close = registry.indexOf('";', open);
    expect(open).toBeGreaterThan(-1);
    expect(close).toBeGreaterThan(open);
    return JSON.parse(registry.slice(open, close + 1)) as string;
}

describe('Support read-tail r23 active-assignment family', () => {
    test('routes the scoped service and company membership probes through the native owner', async () => {
        calls.length = 0;
        const db = {} as never;
        const scope = { company_id: 'company', branch_id: 'branch', department_id: 'department' };
        expect(await serviceMember(db, scope as never, 'user')).toBe(true);
        expect(await companyMember(db, 'company', 'user')).toBe(true);
        expect(calls).toEqual([
            { kind: 'support_rd_service_member', values: ['company', 'user', 'branch', 'department'] },
            { kind: 'support_rd_company_member', values: ['company', 'user'] },
        ]);
    });

    test('deletes the TypeScript renderer and keeps both native literals byte-identical', () => {
        expect(access).not.toContain('SELECT 1 FROM (${identity_accessProjectionSources.assignments})');
        expect(access).not.toContain('SELECT 1 WHERE ${serviceMemberSql}');
        expect(access).not.toContain('activeAssignmentSql');
        expect(access).not.toContain('serviceMemberSql');
        expect(access).not.toContain('identity_accessProjectionSources');
        expect(access).toContain('support_rd_service_member');
        expect(access).toContain('support_rd_company_member');
        expect(rustLiteral('SQL_SERVICE_MEMBER')).toBe(beforeMember);
        expect(rustLiteral('SQL_COMPANY_MEMBER')).toBe(beforeCompany);
        expect(beforeMember.match(/\?/g) ?? []).toHaveLength(4);
        expect(beforeCompany.match(/\?/g) ?? []).toHaveLength(2);
        expect(registry).toContain('pub const RD_SERVICE_MEMBER: &str = "support_rd_service_member"');
        expect(registry).toContain('pub const RD_COMPANY_MEMBER: &str = "support_rd_company_member"');
        expect(registry).toContain('(RD_SERVICE_MEMBER, SQL_SERVICE_MEMBER, 4usize)');
        expect(registry).toContain('(RD_COMPANY_MEMBER, SQL_COMPANY_MEMBER, 2usize)');
        expect(bridge).not.toContain('SUPPORT_RD_SERVICE_MEMBER');
        expect(bridge).not.toContain('SUPPORT_RD_COMPANY_MEMBER');
        expect(bridge).toContain("'support_rd_service_member': 4");
        expect(bridge).toContain("'support_rd_company_member': 2");
        expect(src('public/service-access.ts')).not.toContain('serviceMemberSql');
    });

    test('keeps the earlier helpers and the lock/purchase/native kinds intact', () => {
        expect(access).toContain('support_rd_service_scope_branch');
        expect(access).toContain('support_rd_service_team_snapshot');
        expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
        expect(src('adapters/native_support_read_sql.rs')).toContain('support_rd_ticket_portal_decision_replay');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";');
        expect(src('adapters/support-incidents.ts')).not.toContain('read_incident_workspace');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_INCIDENT_WORKSPACE: &str = "support_rd_incident_workspace";');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_incident_workspace(');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const GD_TICKET_VERSION_ACCESS');
        expect(src('adapters/support-ticket-read.ts')).not.toContain('ticketEligibilitySelect');
        expect(src('adapters/support-evidence.ts')).toContain('support_rd_evidence_eligibility');
        expect(src('adapters/support-ticket-read.ts')).toContain('await runtime.requirePurchase("support.tickets")');
        expect(src('adapters/ticket-portal-unit.ts')).toContain('support_lock_ticket_portal_company');
        expect(src('adapters/native_support_read_sql.rs')).toContain('LOCK TABLE support_tickets,support_ticket_events IN SHARE ROW EXCLUSIVE MODE NOWAIT');
    });

    test('retirement:ts-statements drops from the r46 AFTER=30 to 18', () => {
        let total = 0;
        const walk = (dir: string) => {
            for (const entry of readdirSync(dir, { withFileTypes: true })) {
                const path = resolve(dir, entry.name);
                if (entry.isDirectory()) walk(path);
                else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
            }
        };
        walk(srcRoot);
        // readTailR43ColumnsFromSql and readTailR45AssignmentExistsSql stay
        // retained under retire.support.read-tail-r43-r45-renderers (2 tokens).
        expect(total).toBe(2);
        expect(total).toBeLessThan(30);
    });
});
