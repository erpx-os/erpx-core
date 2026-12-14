import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { finalRootOwnerProjectionSources as identityAccessProjections } from '@erpx/identity-access-server/public/final-root-owner-projection-sources';
import { finalRootOwnerProjectionSources as payrollProjections } from '@erpx/people-payroll-server/public/final-root-owner-projection-sources';
/** Inlined oracle: the retired r45 assignment-EXISTS head; the native registry owns the SQL. */
const readTailR45AssignmentExistsSql = (alias: string, tail: string) =>
    `EXISTS(SELECT 1 FROM (${identityAccessProjections.assignments}) ${alias} WHERE ${tail})`;

/** Inlined oracles: the retired `supportRecipientEligibility` and `supportEligibleFlagSql` renderings. */
const retiredRecipientEligibility = () => `EXISTS(SELECT 1 FROM (${identityAccessProjections.assignments}) a JOIN (${payrollProjections.hr_people}) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (${payrollProjections.hr_engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))`;
const retiredEligibleFlagSql = (predicate: string, alias: string) => `CASE WHEN ${readTailR45AssignmentExistsSql('m', `${predicate} AND m.user_id=?`)} THEN 1 ELSE 0 END ${alias}`;

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (p: string) => readFileSync(resolve(srcRoot, p), 'utf8');
const sla = src('adapters/support-sla.ts');
const bridge = src('adapters/native-support-read.ts');
const registry = src('adapters/native_support_read_sql.rs');
/** Inlined oracle: the retired `supportReviewerCountSql` rendering. */
const reviewerCountSql = (predicate: string) =>
    `(SELECT COUNT(DISTINCT m.user_id) FROM (${identityAccessProjections.assignments}) m WHERE ${predicate})`;

/** Exact projections inlined from the retired support-sla.ts:11-22 literals. */
const policyRecipient = retiredRecipientEligibility()
    .replaceAll('t.company_id', 'p.company_id')
    .replaceAll('t.owner_id', 'm.user_id')
    .replaceAll('t.branch_id', 'NULL::text')
    .replaceAll('t.department_id', 'NULL::text');
const reviewerSql = `m.company_id=p.company_id AND m.user_id<>p.created_by AND m.scope_kind='holding' AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND ${policyRecipient}`;
const flagSql = retiredEligibleFlagSql(reviewerSql, 'actor_eligible');
const beforeWorkspace = `SELECT p.*,${flagSql} FROM support_sla_policies p WHERE p.company_id=? ORDER BY p.created_at DESC,p.id`;
const beforeWork = `SELECT p.*,${flagSql},${reviewerCountSql(reviewerSql)} reviewers FROM support_sla_policies p WHERE p.company_id=? ORDER BY p.updated_at DESC`;

/** Rust string literal -> exact SQL text (the literals carry only " escapes). */
const rustLiteral = (name: string): string => {
    const match = registry.match(new RegExp(`const SQL_${name}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`));
    if (!match) throw new Error(`missing SQL_${name}`);
    return JSON.parse(match[1]!) as string;
};

const selectCount = (): number => {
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
};

describe('Support SLA policy workspace/work native read family (r39)', () => {
    test('both retired owner literals are inlined byte-for-byte in Rust', () => {
        expect(rustLiteral('SLA_POLICY_WORKSPACE')).toBe(beforeWorkspace);
        expect(rustLiteral('SLA_POLICY_WORK')).toBe(beforeWork);
        expect(registry).toContain('pub const RD_SLA_POLICY_WORKSPACE: &str = "support_rd_sla_policy_workspace";');
        expect(registry).toContain('pub const RD_SLA_POLICY_WORK: &str = "support_rd_sla_policy_work";');
        for (const sql of [beforeWorkspace, beforeWork]) {
            expect(sql.startsWith('SELECT p.*,')).toBe(true);
            expect(sql).toContain("iam_role_allows(m.role,m.company_id,'support.manage')");
            expect(sql).toContain("a.scope_node_id=NULL::text");
            expect(sql).toContain('actor_eligible');
            expect(sql).toContain('FROM support_sla_policies p WHERE p.company_id=?');
            expect(sql).not.toContain(';');
        }
        expect(beforeWork).toContain('reviewers FROM support_sla_policies p WHERE p.company_id=? ORDER BY p.updated_at DESC');
        expect(beforeWorkspace).toContain('ORDER BY p.created_at DESC,p.id');
    });

    test('the retained workspace kind carries no TS arity mirror; work uses the mounted native route', () => {
        expect(bridge).not.toContain("SUPPORT_RD_SLA_POLICY_WORKSPACE = 'support_rd_sla_policy_workspace'");
        expect(bridge).not.toContain("SUPPORT_RD_SLA_POLICY_WORK = 'support_rd_sla_policy_work'");
        expect(bridge).not.toContain('[SUPPORT_RD_SLA_POLICY_WORKSPACE]: 2');
        expect(bridge).not.toContain('[SUPPORT_RD_SLA_POLICY_WORK]: 2');
        expect(registry).toContain('    READ_SLA_POLICY_WORKSPACE,\n');
        expect(registry).toContain('    READ_SLA_POLICY_WORK,\n');
        expect(registry).toContain('(RD_SLA_POLICY_WORKSPACE, SQL_SLA_POLICY_WORKSPACE, 2usize)');
        expect(registry).toContain('(RD_SLA_POLICY_WORK, SQL_SLA_POLICY_WORK, 2usize)');
        for (const sql of [beforeWorkspace, beforeWork]) expect((sql.match(/\?/g) ?? []).length).toBe(2);
        expect(sla).toContain('/support/sla/policies');
        expect(sla).not.toContain('nativeSupportReadAll');
    });

    test('the SELECT-token helper is deleted from the owner source', () => {
        expect(sla).not.toContain('policyEligibilitySelect');
        expect(sla).not.toContain('supportEligibleFlagSql');
        expect(sla).not.toContain('supportReviewerCountSql');
        expect(sla).not.toContain('supportRecipientEligibility');
        expect(sla).not.toContain('SELECT p.*,');
        expect(sla).toContain('ERPX_NATIVE_SUPPORT_READ_CONFIG');
        expect(sla).toContain('/support/sla/policies');
    });

    test('locks, advisory and LOCK TABLE stay untouched; eligibility helpers retired', () => {
        expect(src('adapters/support-ticket-read.ts')).toContain("nativeSupportLock('support_lock_ticket_source_row'");
        expect(src('adapters/support-ticket-read.ts')).not.toContain('ticketEligibilitySelect');
        expect(src('adapters/native_support_read_sql.rs')).toContain('LOCK TABLE support_tickets,support_ticket_events IN SHARE ROW EXCLUSIVE MODE NOWAIT');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('pub const LOCK_TICKET_PORTAL_COMPANY: &str = "support_lock_ticket_portal_company";');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('pub const LOCK_TICKET_PORTAL_UNIT: &str = "support_lock_ticket_portal_unit";');
        expect(src('adapters/support-incident-read.ts')).not.toContain('supportEligibleFlagSql(reviewerPredicate');
        expect(src('adapters/support-incident-read.ts')).not.toContain('incidentEligibilitySelect');
        expect(src('adapters/support-ticket-read-sources.ts')).not.toContain('supportReviewerCountSql');
        expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
        expect(registry).not.toContain('LOCK TABLE support_sla_policies');
    });

    test('r47 deletes the replaced reviewer-count renderer and its dead sources', () => {
        expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
        const sources = src('adapters/support-ticket-read-sources.ts');
        expect(sources).not.toContain('supportReviewerCountSql');
        expect(sources).not.toContain('reviewers');
        expect(sources).not.toContain('eligible');
        expect(sources).not.toContain('export const scope =');
        expect(sources).toContain('args = (a: WorkContext)');
        expect(registry).toContain(`(SELECT COUNT(DISTINCT m.user_id) FROM (${identityAccessProjections.assignments}) m WHERE `.replaceAll('"', '\\"'));
        expect(registry).toContain('reviewer_count FROM support_tickets t');
        expect(registry).toContain('reviewer_count FROM support_incidents t');
    });

    test('retains the Support SQL budget and counts the remaining wire plans', () => {
        // R8W471 retired the last bridge tokens; the shared SQL
        // renderers named here were already retired under their own tasks.
        expect(selectCount()).toBe(0);
        expect(selectCount()).toBeLessThanOrEqual(20);
        expect(selectCount()).toBeLessThan(38);
        expect(registry).toContain('assert_eq!(STATEMENTS.len(), 72);');
    });
});
