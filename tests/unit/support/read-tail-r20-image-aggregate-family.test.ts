import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const registry = readFileSync(resolve(srcRoot, 'adapters/native_support_read_sql.rs'), 'utf8');

const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(srcRoot, { recursive: true })) {
        if (!String(rel).endsWith('.ts')) continue;
        total += readFileSync(resolve(srcRoot, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
};

describe('Support read-tail r20 portal image family', () => {
    test('the native registry owns the complete selected CTE and aggregate', () => {
        expect(registry).toContain('pub const RD_TICKET_PORTAL_IMAGE_FULL: &str = "support_rd_ticket_portal_image_full";');
        expect(registry).toContain('pub const RD_TICKET_PORTAL_IMAGE_CORE: &str = "support_rd_ticket_portal_image_core";');
        expect(registry).toContain('WITH selected AS(SELECT * FROM support_ticket_portal_bindings WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb)))');
        expect(registry).toContain('sql_ticket_portal_image_aggregate_full!()');
        expect(registry).toContain('sql_ticket_portal_image_aggregate_core!()');
        expect(existsSync(resolve(srcRoot, 'adapters/ticket-portal-image-sql.ts'))).toBe(false);
    });

    test('retirement:ts-statements is 0 after the R8W471 bridge token retirement', () => {
        // R8W471 retired the bridge doc-comment token; none remain.
        expect(totalSelects()).toBe(0);
    });
});
