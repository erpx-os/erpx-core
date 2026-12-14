import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { finalRootOwnerProjectionSources as identityAccessProjections } from '@erpx/identity-access-server/public/final-root-owner-projection-sources';
import { finalRootOwnerProjectionSources as payrollProjections } from '@erpx/people-payroll-server/public/final-root-owner-projection-sources';

/** Inlined oracle: the retired `supportRecipientEligibility` rendering. */
const retiredRecipientEligibility = () => `EXISTS(SELECT 1 FROM (${identityAccessProjections.assignments}) a JOIN (${payrollProjections.hr_people}) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (${payrollProjections.hr_engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))`;
/** Inlined oracle: the retired assignment-access rendering; the native registry owns the SQL. */
const supportAssignmentAccessSql = (alias: string, pad: string, tail: string) =>
    `EXISTS(SELECT 1 FROM (${identityAccessProjections.assignments}) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=${alias}.company_id\n${pad}AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n${tail})`;

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const registry = src('adapters/native_support_read_sql.rs');
const evidence = src('adapters/support-evidence.ts');

/** Exact retired TypeScript ticket-identity guard renderer. */
const ticketGuard = (predicate: string) =>
    `EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=? AND ${predicate})`;
const access = supportAssignmentAccessSql('t', '   ', `   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)
   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))`);

function guardCondition(name: string): string {
    const match = registry.match(new RegExp(`const GUARD_${name}: NativeSupportGuard = NativeSupportGuard \\{\\s*kind: [^,]+,\\s*condition: ("(?:[^"\\\\]|\\\\.)*"),`));
    if (!match) throw new Error(`missing GUARD_${name}`);
    return JSON.parse(match[1]!) as string;
}

function selectCount() {
    let total = 0;
    const walk = (dir: string) => {
        for (const entry of readdirSync(dir, { withFileTypes: true })) {
            const path = resolve(dir, entry.name);
            if (entry.isDirectory()) walk(path);
            else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
        }
    };
    walk(srcRoot);
    return total;
}

describe('Support read-tail r32 ticket-identity parameterized family', () => {
    test('one canonical ticket-identity guard lives in the native registry', () => {
        expect(existsSync(resolve(srcRoot, 'adapters/ticket-guard-sources.ts'))).toBe(false);
        expect(registry).toContain('EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=? AND t.version=? AND t.company_id=?');
    });

    test('guard and evidence eligibility match the retired literals byte-for-byte', () => {
        const eligible = retiredRecipientEligibility();
        const predicate = `t.company_id=? AND t.version=? AND t.status IN ('open','in_progress','waiting_customer') AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?)`;
        expect(guardCondition('TICKET_VERSION_ACCESS')).toBe(ticketGuard(`t.version=? AND t.company_id=? AND ${access}`));
        expect(guardCondition('EVIDENCE_MANAGER')).toBe(ticketGuard(`${predicate} AND ${eligible.replaceAll('t.owner_id', '?::text')}`));
        expect(guardCondition('EVIDENCE_OWNER')).toBe(ticketGuard(`${predicate} AND ${eligible} AND t.owner_id=?`));
    });

    test('callers compose the family with no private SELECT copy', () => {
        expect(evidence).toContain('support_rd_evidence_eligibility');
        expect(evidence).not.toContain('ticketByIdSql');
        expect(evidence).not.toContain('ticketGuardExistsSql');
        expect(evidence).not.toContain('SELECT 1 AS ok FROM support_tickets');
        expect(evidence.match(/nativeSupportReadFirst\('support_rd_evidence_eligibility'/g) ?? []).toHaveLength(1);
        expect(src('adapters/support-ticket-read.ts')).toContain("nativeSupportGuard('support_gd_ticket_version_access'");
    });

    test('locks and native read kinds stay native', () => {
        expect(evidence).not.toMatch(/LOCK TABLE|pg_advisory_xact_lock/);
        expect(evidence).toContain('nativeSupportReadRuntime');
        expect(evidence).not.toContain('supportEvidence(');
        expect(src('adapters/native_support_read_sql.rs')).toContain('pub const RD_EVIDENCE_ITEMS: &str = "support_rd_evidence_items";');
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_evidence_items(');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('pub const LOCK_TICKET_PORTAL_COMPANY: &str = "support_lock_ticket_portal_company";');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('LOCK TABLE support_tickets,support_ticket_events');
        expect(src('adapters/native-support-read.ts')).not.toContain('SUPPORT_RD_SLA_ALERTS');
        expect(src('adapters/native-support-read.ts')).toContain("'support_rd_sla_alerts': 6");
        expect(src('adapters/native-support-read.ts')).not.toContain('SUPPORT_RD_TICKET_RECIPIENTS');
        expect(src('adapters/native-support-read.ts')).toContain("'support_rd_ticket_recipients': 6");
    });

    test('retirement:ts-statements is strictly below the r32 BEFORE=46 baseline', () => {
        expect(selectCount()).toBe(0);
        expect(selectCount()).toBeLessThan(44);
    });
});
