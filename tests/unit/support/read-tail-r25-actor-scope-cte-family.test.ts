import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));
const workforceCalls = vi.hoisted(() => [] as { database: unknown; actor: unknown }[]);
vi.mock('@erpx/identity-access-server/public/record-source-authority', () => ({
    identityAccessWorkforceActorScope: async (database: unknown, actor: unknown) => {
        workforceCalls.push({ database, actor });
        return { first: async () => true };
    },
}));
vi.mock('@erpx/commercial-server/public/purchase-command-boundary', () => ({
    checkPurchasedCapability: async () => true,
    purchaseCommandFailure: () => null,
}));
const moduleChecks = vi.hoisted(() => [] as { companyId: string; moduleId: string }[]);
vi.mock('@erpx/pms-server/public/feature-availability', () => ({
    assertProductionModuleEnabled: async (_db: unknown, companyId: string, moduleId: string) => {
        moduleChecks.push({ companyId, moduleId });
    },
}));

import { ticketPortalCapability } from '../../../modules/support/server/src/adapters/ticket-portal-unit';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (p: string) => readFileSync(resolve(srcRoot, p), 'utf8');
const portal = src('adapters/ticket-portal-unit.ts');

/** The workforce probe delegates to identityAccessWorkforceActorScope, whose
 * IA_WORKFORCE_ACTOR_SCOPE_* native kinds render the former actor-scope CTE
 * statement (19/25/23/29 binds); see identity_access read-tail-r31-dedupe pins.
 * The TS actorScopeCteSql helper that used to share that fragment is gone. */

type Call = { sql: string; values: unknown[] };
function capture() {
    const calls: Call[] = [];
    const db = {
        prepare(sql: string) {
            const call: Call = { sql, values: [] };
            calls.push(call);
            return {
                bind(...values: unknown[]) { call.values = values; return this; },
                async first() { return true; },
            };
        },
    } as unknown as import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase;
    return { db, calls };
}

const actor = { companyId: 'company', branchId: 'branch', departmentId: 'department' } as never;

describe('Support read-tail r25 actor-scope CTE family', () => {
    test('the TS workforce scope helper is gone; the native IA workforce scope kinds own the actor-scope CTE', () => {
        expect(existsSync(resolve(srcRoot, 'adapters/workforce-actor-scope-read.ts'))).toBe(false);
        expect(existsSync(resolve(srcRoot, 'adapters/actor-scope-read-sql.ts'))).toBe(false);
        expect(portal.match(/actorScopeCteSql\(/g) ?? []).toHaveLength(0);
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const GD_TICKET_VERSION_ACCESS');
    });

    test('no TS workforce call site remains', () => {
        expect(existsSync(resolve(srcRoot, 'adapters/workforce-actor-scope-read.ts'))).toBe(false);
        expect(portal).not.toContain('scheduledFeaturePredicate');
    });

    test('the portal feature probe uses the exported PMS module helper', async () => {
        const { db } = capture();
        moduleChecks.length = 0;
        await ticketPortalCapability(db, 'company', 'history');
        expect(moduleChecks).toEqual([{ companyId: 'company', moduleId: 'support' }]);
    });

    test('keeps locks, purchases, native readers and prior dedupe families intact', () => {
        expect(portal).toContain('support_lock_ticket_portal_company');
        expect(portal).toContain('support_lock_ticket_portal_unit');
        expect(src('adapters/native_support_read_sql.rs')).toContain('LOCK TABLE support_tickets,support_ticket_events IN SHARE ROW EXCLUSIVE MODE NOWAIT');
        expect(src('adapters/support-ticket-read.ts')).toContain("nativeSupportLock('support_lock_ticket_source_row'");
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
    });

    test('retirement:ts-statements stays strictly below the r25 BEFORE=54 baseline', () => {
        let total = 0;
        const walk = (dir: string) => {
            for (const entry of readdirSync(dir, { withFileTypes: true })) {
                const path = resolve(dir, entry.name);
                if (entry.isDirectory()) walk(path);
                else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
            }
        };
        walk(srcRoot);
        // readTailR43ColumnsFromSql and readTailR45AssignmentExistsSql stay
        // retained under retire.support.read-tail-r43-r45-renderers (2 tokens).
        // The workforce probe's inline SELECT retired into the IA_WORKFORCE_*
        // native kinds via identityAccessWorkforceActorScope (10 -> 9), and the
        // now-unused TS actorScopeCteSql helper is deleted (9 -> 8).
        expect(total).toBe(3);
        expect(total).toBeLessThan(50);
    });
});
