import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

const { reads } = vi.hoisted(() => ({ reads: [] as { kind: string; values: readonly unknown[] }[] }));

vi.mock('server-only', () => ({}));
vi.mock('@erpx/support-server/adapters/native-support-read', async (importOriginal) => {
    const original = await importOriginal<typeof import('../../../modules/support/server/src/adapters/native-support-read')>();
    return {
        ...original,
        nativeSupportReadAll: async (kind: string, values: readonly unknown[]) => {
            reads.push({ kind, values });
            return { results: [{ image: `${kind}:${String(values[0])}` }], success: true, meta: { changes: 0, duration: 0 } };
        },
    };
});

import { supportTicketPortalImage } from '@erpx/support-server/adapters/ticket-portal-sources';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const registry = readFileSync(resolve(srcRoot, 'adapters/native_support_read_sql.rs'), 'utf8');
const sources = readFileSync(resolve(srcRoot, 'adapters/ticket-portal-sources.ts'), 'utf8');

const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(srcRoot, { recursive: true })) {
        if (!String(rel).endsWith('.ts')) continue;
        total += readFileSync(resolve(srcRoot, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
};

describe('Support read-tail r20 portal image family', () => {
    test('selects the full and core image kinds with one scalar binding-id JSON bind', async () => {
        expect(await supportTicketPortalImage({} as never, ['b1', 'b2'])).toBe(
            'support_rd_ticket_portal_image_full:["b1","b2"]',
        );
        expect(reads.map(read => read.kind)).toEqual([
            'support_rd_ticket_portal_image_full',
        ]);
        expect(reads.map(read => read.values)).toEqual([
            [JSON.stringify(['b1', 'b2'])],
        ]);
    });

    test('keeps the empty selection as the retired literal without a native plan', async () => {
        reads.length = 0;
        expect(await supportTicketPortalImage({} as never, [])).toBe('[]');
        expect(reads).toHaveLength(0);
    });

    test('the native registry owns the complete selected CTE and aggregate', () => {
        expect(registry).toContain('pub const RD_TICKET_PORTAL_IMAGE_FULL: &str = "support_rd_ticket_portal_image_full";');
        expect(registry).toContain('pub const RD_TICKET_PORTAL_IMAGE_CORE: &str = "support_rd_ticket_portal_image_core";');
        expect(registry).toContain('WITH selected AS(SELECT * FROM support_ticket_portal_bindings WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb)))');
        expect(registry).toContain('sql_ticket_portal_image_aggregate_full!()');
        expect(registry).toContain('sql_ticket_portal_image_aggregate_core!()');
        expect(sources).not.toContain('portalImageSelectedCte');
        expect(sources).not.toContain('supportTicketPortalCoreImage');
        expect(sources).not.toContain('SELECT jsonb_build_array(');
        expect(existsSync(resolve(srcRoot, 'adapters/ticket-portal-image-sql.ts'))).toBe(false);
    });

    test('retirement:ts-statements is 1 with only the bridge doc comment remaining', () => {
        // Sole remaining token: the bridge doc comment in
        // native-support-read.ts (family-5 cutover retired the rest).
        expect(totalSelects()).toBe(1);
    });
});
