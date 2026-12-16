import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const support = src('adapters/support.ts');
const bridge = src('adapters/native-support-read.ts');
const registry = src('adapters/native_support_read_sql.rs');

const kind = 'support_rd_customer_contact_notes';
const retiredSelect = 'SELECT id,version,channel,occurred_at,body FROM (SELECT "id","company_id","customer_id","order_id","channel","occurred_at","body","status","version","created_by","created_at","updated_at" FROM customer_contact_notes) customer_contact_notes WHERE order_id=? AND company_id=? AND status=\'active\' ORDER BY occurred_at DESC';
const rustLiteral = retiredSelect.replaceAll('"', '\\"');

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

describe('Support read-tail r35 customer-contact-notes native kind', () => {
    test('the detail notes read is Rust-owned and the TS wrapper is gone', () => {
        expect(support).not.toContain('SUPPORT_RD_CUSTOMER_CONTACT_NOTES');
        expect(support).not.toContain('SUPPORT_RD_SLA_POLICY_APPROVED');
        expect(support).not.toContain('supportDetail');
        expect(support).not.toContain(kind);
        expect(src('adapters/support_ticket_read.rs')).toContain('pub async fn read_customer_contact_notes(');
        expect(src('adapters/support_ticket_read.rs')).toContain("FROM customer_contact_notes WHERE order_id=$1 AND company_id=$2 AND status='active'");
        expect(support).not.toContain(retiredSelect);
        expect(support).not.toContain('salesProjectionSources');
        expect(retiredSelect.match(/\?/g) ?? []).toHaveLength(2);
        expect(retiredSelect).toContain("order_id=? AND company_id=? AND status='active' ORDER BY occurred_at DESC");
    });

    test('the bridge carries no TS arity mirror for the kind', () => {
        expect(bridge).not.toContain('SUPPORT_RD_CUSTOMER_CONTACT_NOTES');
        expect(bridge).not.toContain("'support_rd_customer_contact_notes': 2,");
        expect(bridge.match(/support_rd_customer_contact_notes/g) ?? []).toHaveLength(0);
    });

    test('the Rust registry owns the retired literal verbatim at 36->37 kinds', () => {
        expect(registry).toContain(`RD_CUSTOMER_CONTACT_NOTES: &str = "${kind}"`);
        expect(registry).toContain(`"${rustLiteral}"`);
        expect(registry).toContain('kind: RD_CUSTOMER_CONTACT_NOTES,');
        expect(registry).toContain('    READ_CUSTOMER_CONTACT_NOTES,\n');
        expect(registry).toContain('assert_eq!(STATEMENTS.len(), 72);');
        expect(registry).toContain('RD_CUSTOMER_CONTACT_NOTES, SQL_CUSTOMER_CONTACT_NOTES, 2usize');
        expect(registry).toContain('customer_contact_notes_read_renders_the_retired_owner_literal_byte_for_byte');
        expect(registry).toContain('let notes = read_statement(RD_CUSTOMER_CONTACT_NOTES).expect("customer contact notes read");');
        expect(registry).toContain('sql.contains("customer_contact_notes")');
    });

    test('locks, advisory and other registered kinds stay untouched', () => {
        expect(src('adapters/native_support_lock_sql.rs')).toContain('LOCK TABLE support_tickets,support_ticket_events');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('pub const LOCK_TICKET_PORTAL_COMPANY: &str = "support_lock_ticket_portal_company";');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('LOCK TABLE command_receipts,command_assertions,audit_events,outbox_events IN SHARE ROW EXCLUSIVE MODE');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
        for (const kept of [
            'support_rd_ticket_recipients',
            'support_rd_sla_alerts',
            'support_rd_ticket_portal_ticket_image',
            'support_rd_sla_policy_approved',
        ]) expect(bridge).not.toContain(kept);
        for (const kept of [
            'READ_TICKET_RECIPIENTS',
            'READ_SLA_ALERTS',
            'READ_TICKET_PORTAL_TICKET_IMAGE',
            'READ_SLA_POLICY_APPROVED',
        ]) expect(registry).toContain(`    ${kept},\n`);
    });

    test('retirement:ts-statements is strictly below the r34 AFTER=44 baseline', () => {
        // R8W471 retired the last bridge tokens; the r43/r45 renderers
        // named here were already retired under their own tasks.
        expect(selectCount()).toBe(0);
        expect(selectCount()).toBeLessThan(44);
    });
});
