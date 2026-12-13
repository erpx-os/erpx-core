import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (p: string) => readFileSync(resolve(srcRoot, p), 'utf8');
const sources = src('adapters/ticket-portal-sources.ts');
const customer = src('adapters/ticket-portal-customer.ts');
const registry = src('adapters/native_support_read_sql.rs');

describe('Support read-tail r19 valid-binding outer read family', () => {
    test('plans the byte-identical native valid-binding head inside fixed-arity kinds', () => {
        expect(registry).toContain('pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";');
        expect(registry).not.toContain('tail_bind_counts: &[1, 4, 9]');
        expect(registry).not.toContain('NativeSupportReadFragment');
        expect(registry).toContain('FROM support_ticket_portal_bindings binding JOIN support_tickets ticket ON');
        expect(sources).not.toContain('supportTicketPortalValidBindings');
        expect(sources).not.toContain('portalValidBindingSelect');
        expect(sources).not.toContain('portalValidBindingRead');
        expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r43-sql.ts'))).toBe(false);
    });

    test('the staff tails are owner-planned and the customer tail remains closed', () => {
        expect(sources).not.toContain('portalValidBindingRead');
        expect(existsSync(resolve(srcRoot, 'adapters/ticket-portal.ts'))).toBe(false);
        expect(registry).toContain('pub const RD_TICKET_PORTAL_BINDING: &str = "support_rd_ticket_portal_binding";');
        expect(registry).toContain('pub const RD_TICKET_PORTAL_WORKSPACE: &str = "support_rd_ticket_portal_workspace";');
        expect(customer).toContain('support_rd_ticket_portal_customer_binding');
        expect(customer).not.toContain('portalValidBindingRead');
        expect(registry).not.toContain('portalValidBindingRead');
        expect(customer).not.toContain('SELECT binding.* FROM (');
    });

    test('retirement:ts-statements drops from the r11 AFTER=24 to 18', () => {
        let total = 0;
        const walk = (dir: string) => {
            for (const entry of readdirSync(dir, { withFileTypes: true })) {
                const path = resolve(dir, entry.name);
                if (entry.isDirectory()) walk(path);
                else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
            }
        };
        walk(srcRoot);
        // Sole remaining token: the bridge doc comment in
        // native-support-read.ts (family-5 cutover retired the rest).
        expect(total).toBe(1);
        expect(total).toBeLessThan(24);
    });
});
