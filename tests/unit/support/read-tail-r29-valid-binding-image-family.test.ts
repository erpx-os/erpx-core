import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { beforeAll, describe, expect, test, vi } from 'vitest';

const { fragments, reads } = vi.hoisted(() => ({ fragments: { valid: '' }, reads: [] as { kind: string; values: readonly unknown[] }[] }));

vi.mock('server-only', () => ({}));
vi.mock('@erpx/support-server/adapters/native-support-read', async (importOriginal) => {
    const original = await importOriginal<typeof import('../../../modules/support/server/src/adapters/native-support-read')>();
    return {
        ...original,
        nativeSupportReadFragment: async (kind: string) =>
            kind.endsWith('_valid_bindings') ? fragments.valid : (() => { throw new Error(`unexpected fragment ${kind}`); })(),
        nativeSupportReadAll: async (kind: string, values: readonly unknown[]) => {
            reads.push({ kind, values });
            return { results: [{ image: 'native-image' }], success: true, meta: { changes: 0, duration: 0 } };
        },
    };
});

import { supportTicketPortalImage } from '@erpx/support-server/adapters/ticket-portal-sources';
import { packageClockSql, purchasedCapabilityPredicate } from '@erpx/commercial-server/public/purchased-capability-sql';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const registry = src('adapters/native_support_read_sql.rs');

const identitySql = (alias: string) =>
    `jsonb_build_object('companyId',${alias}.company_id,'branchId',${alias}.branch_id,'departmentId',${alias}.department_id,'sourceKind',${alias}.source_kind,'orderId',${alias}.order_id,'customerId',${alias}.customer_id,'sourceRecord',${alias}.source_record_json)`;
/** Exact pre-r29 valid-binding subquery from HEAD. */
const validBefore = `SELECT binding.* FROM support_ticket_portal_bindings binding JOIN support_tickets ticket ON ticket.id=binding.ticket_id AND ticket.company_id=binding.company_id AND ticket.source_kind<>'field_service' AND binding.source_identity=${identitySql('ticket')} JOIN command_receipts birth ON birth.command_id=binding.prepare_command_id AND birth.operation='support.ticket-portal.prepare' AND birth.record_id=binding.id AND birth.actor_id=binding.prepared_by AND birth.authority_json::jsonb->>'companyId'=binding.company_id AND birth.result_json::jsonb->>'id'=binding.id AND birth.result_json::jsonb->>'status'='draft' AND birth.result_json::jsonb->>'version'='1'`;
/** Exact pre-r19/r20 unambiguous outer read + image oracles from HEAD. */
const staffBefore = `SELECT * FROM (${validBefore}) binding WHERE binding.id=?`;
const prefixBefore = `SELECT binding.* FROM (${validBefore}) binding`;
const purchased = ['support.tickets', 'support.portal']
    .map(capability => purchasedCapabilityPredicate('binding.company_id', capability, 'history', 'support_portal_clock.now_ms'))
    .join(' AND ');
const purchaseBefore = `EXISTS(WITH support_portal_clock AS MATERIALIZED(SELECT ${packageClockSql} now_ms) SELECT 1 FROM support_portal_clock WHERE ${purchased})`;


function rustFragment(name: string): string {
    const constMatch = registry.match(new RegExp(`const SQL_${name}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`));
    if (constMatch) return JSON.parse(constMatch[1]!) as string;
    const macroMatch = registry.match(new RegExp(`macro_rules! sql_${name.toLowerCase()}\\s*\\{\\s*\\(\\)\\s*=>\\s*\\{\\s*("(?:[^"\\\\]|\\\\.)*")`));
    if (!macroMatch) throw new Error(`missing SQL_${name}`);
    return JSON.parse(macroMatch[1]!) as string;
}

/** Resolve a const built with concat! over the valid-binding macro and literals. */
function rustConcat(name: string): string {
    const match = registry.match(new RegExp(`const SQL_${name}: &str = concat!\\(([\\s\\S]*?)\\n\\);`));
    if (!match) throw new Error(`missing concat SQL_${name}`);
    return [...match[1]!.matchAll(/(sql_ticket_portal_customer_purchase!\(\))|(sql_ticket_portal_valid_bindings!\(\))|("((?:[^"\\\\]|\\\\.)*)")/g)]
        .map(part => part[1] !== undefined ? purchaseBefore : part[2] !== undefined ? validBefore : JSON.parse(`"${part[4]!}"`) as string)
        .join('');
}

beforeAll(() => {
    fragments.valid = rustFragment('TICKET_PORTAL_VALID_BINDINGS');
});

function capture() {
    return {
        prepare(sql: string) {
            return { bind: () => ({ first: async () => sql }) };
        },
    } as never;
}

describe('Support read-tail r29 valid-binding + image family', () => {
    test('plans the native valid-binding fragment and pins the 1/4/9 tail shapes', () => {
        expect(fragments.valid).toBe(validBefore);
        expect(registry).toContain('pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";');
        expect(registry).toContain('tail_bind_counts: &[1, 4, 9]');
        expect(registry).toContain('const FRAGMENTS: &[NativeSupportReadFragment] = &[');
    });

    test('the static customer purchase scope is byte-identical in the native fragment', () => {
        expect(rustFragment('TICKET_PORTAL_CUSTOMER_PURCHASE')).toBe(purchaseBefore);
        expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_PURCHASE: &str = "support_rd_ticket_portal_customer_purchase";');
        const customer = src('adapters/ticket-portal-customer.ts');
        expect(customer).not.toContain("nativeSupportReadFragment('support_rd_ticket_portal_customer_purchase',0)");
        expect(customer).toContain('support_rd_ticket_portal_customer_binding');
        expect(customer).toContain("scheduledFeaturePredicate('binding.company_id','support')");
        expect(customer).not.toContain('purchasedCapabilityPredicate');
        expect(customer).not.toContain('packageClockSql');
    });

    test('the dead TS head renderer is gone and the staff tail is the native binding kind', () => {
        const sources = src('adapters/ticket-portal-sources.ts');
        expect(sources).not.toContain('portalValidBindingRead');
        expect(sources).not.toContain('readTailR43ColumnsFromSql');
        expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r43-sql.ts'))).toBe(false);
        expect(rustConcat('TICKET_PORTAL_BINDING')).toBe(staffBefore);
    });

    test('the staff and customer tails are native reads', () => {
        const customer = src('adapters/ticket-portal-customer.ts');
        expect(existsSync(resolve(srcRoot, 'adapters/ticket-portal.ts'))).toBe(false);
        expect(registry).toContain('pub const RD_TICKET_PORTAL_BINDING: &str = "support_rd_ticket_portal_binding";');
        expect(registry).toContain('pub const RD_TICKET_PORTAL_WORKSPACE: &str = "support_rd_ticket_portal_workspace";');
        expect(customer).toContain('support_rd_ticket_portal_customer_binding');
        expect(customer).toContain('support_rd_ticket_portal_customer_binding_prod');
        expect(customer).toContain('support_rd_ticket_portal_customer_binding_eng');
        expect(customer).not.toContain('portalValidBindingRead');
        expect(registry).not.toContain('portalValidBindingRead');
        expect(registry).not.toContain('portalValidBindingSelect');
        expect(customer).not.toContain('portalValidBindingSelect');
        expect(src('adapters/ticket-portal-sources.ts')).not.toContain('supportTicketPortalValidBindings');
    });

    test('the staff binding and workspace tails are byte-identical native reads', () => {
        const bindingBefore = `SELECT * FROM (${validBefore}) binding WHERE binding.id=?`;
        const workspaceBefore = `SELECT binding.* FROM (${validBefore}) binding JOIN support_tickets ticket ON ticket.id=binding.ticket_id WHERE binding.company_id=? AND (?::text IS NULL OR ticket.branch_id=?) AND (?::text IS NULL OR ticket.department_id=?) AND (?::text IS NULL OR binding.ticket_id=?) AND (?::text IS NULL OR binding.id=?) ORDER BY binding.updated_at DESC,binding.id LIMIT 100`;
        expect(rustConcat('TICKET_PORTAL_BINDING')).toBe(bindingBefore);
        expect(rustConcat('TICKET_PORTAL_WORKSPACE')).toBe(workspaceBefore);
        expect(registry).toContain('pub const RD_TICKET_PORTAL_BINDING: &str = "support_rd_ticket_portal_binding";');
        expect(registry).toContain('pub const RD_TICKET_PORTAL_WORKSPACE: &str = "support_rd_ticket_portal_workspace";');
    });

    test('the customer binding tails render byte-identically over the native head and purchase scope', () => {
        const tail = ` JOIN support_ticket_portal_identities identity ON identity.binding_id=binding.id AND identity.user_id=? AND identity.email=binding.email WHERE binding.id=? AND binding.email=? AND binding.status='approved' AND binding.expires_at>? AND (${purchaseBefore} AND `;
        expect(rustConcat('TICKET_PORTAL_CUSTOMER_BINDING')).toBe(`${prefixBefore}${tail}TRUE)`);
        expect(rustConcat('TICKET_PORTAL_CUSTOMER_BINDING_PROD')).toBe(`${prefixBefore}${tail}FALSE)`);
        expect(rustConcat('TICKET_PORTAL_CUSTOMER_BINDING_ENG')).toBe(`${prefixBefore}${tail}__ENG_SCHEDULED__)`);
        expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING: &str = "support_rd_ticket_portal_customer_binding";');
        expect(registry).toContain('pub const RD_TICKET_PORTAL_CUSTOMER_BINDING_PROD: &str =');
        expect(registry).toContain('pub fn customer_binding_eng_statement(scheduled: &str) -> Option<String>');
    });

    test('image family selects the complete native read kinds with one JSON bind', async () => {
        reads.length = 0;
        expect(await supportTicketPortalImage(capture(), ['b1', 'b2'])).toBe('native-image');
        expect(reads).toEqual([
            { kind: 'support_rd_ticket_portal_image_full', values: [JSON.stringify(['b1', 'b2'])] },
        ]);
        expect(registry).toContain('WITH selected AS(SELECT * FROM support_ticket_portal_bindings WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb)))');
    });

    test('locks, purchase gates and prior helpers stay native', () => {
        const unit = src('adapters/ticket-portal-unit.ts');
        expect(unit).toContain('support_lock_ticket_portal_unit');
        expect(unit).toContain('support_lock_ticket_portal_company');
        expect(unit).toContain('assertProductionModuleEnabled(');
        const sources = src('adapters/ticket-portal-sources.ts');
        expect(src('adapters/native_support_read_sql.rs')).toContain('support_rd_ticket_portal_decision_replay');
        expect(src('adapters/native_support_lock_sql.rs')).toContain('LOCK TABLE support_tickets,support_ticket_events');
        expect(sources).toContain('support_rd_ticket_portal_image_full');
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
        // readTailR43ColumnsFromSql and readTailR45AssignmentExistsSql stay
        // retained under retire.support.read-tail-r43-r45-renderers (2 tokens).
        expect(total).toBe(2);
        expect(total).toBeLessThan(24);
    });
});
